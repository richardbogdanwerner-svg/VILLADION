"""Desktop input backend built on PyAutoGUI.

PyAutoGUI is imported lazily. This keeps the UI responsive during startup and
lets the application open on systems without a desktop session (for example
when settings are edited over a remote session). Input calls fail with a clear
message instead of crashing the application.
"""

from __future__ import annotations

import logging
import time
from typing import Any

log = logging.getLogger("villadion.backend")


class InputBackendError(RuntimeError):
    """PyAutoGUI cannot send input on this system."""


class PyAutoGuiBackend:
    """Send keyboard and mouse input through PyAutoGUI."""

    def __init__(self) -> None:
        self._gui: Any = None

    def _load(self) -> Any:
        if self._gui is not None:
            return self._gui
        try:
            import pyautogui

            pyautogui.FAILSAFE = True
            pyautogui.PAUSE = 0.02
            self._gui = pyautogui
        except Exception as exc:
            raise InputBackendError(
                "Desktop input is not available. Run VILLADION in a normal desktop session "
                f"(PyAutoGUI could not start: {exc})."
            ) from None
        return self._gui

    def press_key(self, key: str) -> None:
        self._load().press(key)

    def key_down(self, key: str) -> None:
        self._load().keyDown(key)

    def key_up(self, key: str) -> None:
        try:
            self._load().keyUp(key)
        except Exception:
            log.exception("Failed to release key [%s]", key)

    def click(self, button: str = "left", clicks: int = 1) -> None:
        self._load().click(button=button, clicks=clicks, interval=0.08)


class RecordingBackend:
    """Small in-memory backend used by tests and diagnostics."""

    def __init__(self) -> None:
        self.events: list[tuple] = []

    def press_key(self, key: str) -> None:
        self.events.append(("press", key, time.monotonic()))

    def key_down(self, key: str) -> None:
        self.events.append(("down", key, time.monotonic()))

    def key_up(self, key: str) -> None:
        self.events.append(("up", key, time.monotonic()))

    def click(self, button: str = "left", clicks: int = 1) -> None:
        self.events.append(("click", button, clicks, time.monotonic()))
