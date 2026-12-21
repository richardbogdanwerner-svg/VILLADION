"""Foreground window checks used by the focus guard.

The guard is available on Windows. On other systems it reports ``available =
False`` and ``is_target_active`` returns True, so the rest of the application
keeps working without this optional protection.
"""

from __future__ import annotations

import sys


def target_matches(window_title: str | None, target: str) -> bool:
    """Return True when ``target`` is empty or appears in ``window_title``."""
    wanted = (target or "").strip().casefold()
    if not wanted:
        return True
    if not window_title:
        return False
    return wanted in window_title.casefold()


class FocusGuard:
    """Read the title of the foreground window."""

    def __init__(self) -> None:
        self._available = sys.platform == "win32"

    @property
    def available(self) -> bool:
        return self._available

    def current_title(self) -> str | None:
        if not self._available:
            return None
        try:
            import ctypes

            user32 = ctypes.windll.user32  # type: ignore[attr-defined]
            handle = user32.GetForegroundWindow()
            if not handle:
                return None
            length = user32.GetWindowTextLengthW(handle)
            buffer = ctypes.create_unicode_buffer(length + 1)
            user32.GetWindowTextW(handle, buffer, length + 1)
            return buffer.value
        except Exception:
            return None

    def is_target_active(self, target: str) -> bool:
        """Return False only when the guard is available and focus is elsewhere."""
        if not self._available or not (target or "").strip():
            return True
        return target_matches(self.current_title(), target)
