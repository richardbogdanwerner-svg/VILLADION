"""VILLADION entry point.

Run with::

    python main.py

Set ``VILLADION_DATA_DIR`` to use a different data folder (useful for tests
or for a portable setup). The older ``FISCH_MACRO_DATA_DIR`` variable still works.
"""

from __future__ import annotations

import logging
import sys
import traceback

from PySide6.QtWidgets import QApplication, QMessageBox

from config.manager import ConfigManager
from ui.main_window import MainWindow
from ui.theme import apply_theme
from ui.widgets import make_app_icon
from utils.logging_setup import configure_logging
from utils.paths import APP_NAME, APP_PUBLISHER, APP_TITLE, APP_VERSION


def _install_exception_hook(logger: logging.Logger) -> None:
    def hook(exc_type, exc_value, exc_tb):  # type: ignore[no-untyped-def]
        if issubclass(exc_type, KeyboardInterrupt):
            sys.__excepthook__(exc_type, exc_value, exc_tb)
            return
        logger.critical("Unhandled exception:\n%s", "".join(traceback.format_exception(exc_type, exc_value, exc_tb)))
        try:
            QMessageBox.critical(
                None,
                APP_TITLE,
                "An unexpected error occurred.\n\n"
                f"{exc_value}\n\n"
                "The error was written to the log file. If a macro was running, press the emergency stop key or restart the app.",
            )
        except Exception:
            pass

    sys.excepthook = hook


def main(argv: list[str] | None = None) -> int:
    app = QApplication(sys.argv if argv is None else argv)
    app.setApplicationName(APP_NAME)
    app.setApplicationDisplayName(APP_TITLE)
    app.setApplicationVersion(APP_VERSION)
    app.setOrganizationName(APP_PUBLISHER)
    app.setStyle("Fusion")

    try:
        cfg = ConfigManager()
    except Exception as exc:
        QMessageBox.critical(None, APP_TITLE, f"VILLADION could not prepare its data folder:\n\n{exc}")
        return 1

    configure_logging(cfg.logs_dir, cfg.settings, force=True)
    logger = logging.getLogger("villadion.main")
    _install_exception_hook(logger)
    logger.info("VILLADION %s starting. Data folder: %s", APP_VERSION, cfg.data_dir)

    apply_theme(app, cfg.settings["theme"])
    app.setWindowIcon(make_app_icon())

    if cfg.settings["startup"].get("backup_on_launch", True):
        try:
            path = cfg.auto_backup("launch")
            if path is not None:
                logger.info("Startup backup created: %s", path.name)
        except Exception:
            logger.exception("Startup backup failed")

    try:
        window = MainWindow(cfg)
    except Exception as exc:
        logger.exception("Could not create the main window")
        QMessageBox.critical(None, APP_TITLE, f"VILLADION could not start its interface:\n\n{exc}")
        return 1

    window.show()
    exit_code = app.exec()
    logger.info("VILLADION stopped with exit code %s.", exit_code)
    return int(exit_code)


if __name__ == "__main__":
    raise SystemExit(main())
