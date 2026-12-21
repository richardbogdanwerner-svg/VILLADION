"""Shared base for pages."""

from __future__ import annotations

from typing import Any

from PySide6.QtWidgets import QWidget


class BasePage(QWidget):
    """A page receives the main window and reacts to engine events."""

    def __init__(self, main: Any) -> None:
        super().__init__()
        self.main = main
        self.cfg = main.cfg
        self.controller = main.controller

    def on_show(self) -> None:
        """Called when the page becomes visible."""

    def apply_engine_state(self, state: str) -> None:
        """Called after an engine state change (stopped, starting, running, paused)."""

    def apply_engine_status(self, message: str, level: str) -> None:
        """Called for every engine status message."""

    def apply_cycle(self, info: dict[str, Any]) -> None:
        """Called after each completed macro cycle."""
