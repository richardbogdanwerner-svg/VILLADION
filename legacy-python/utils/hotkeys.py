"""Global hotkeys backed by pynput.

Only a small set of safe keys is accepted for global hotkeys (F1-F12, Pause
and Scroll Lock). Letter keys are rejected because a global letter hotkey
would fire while the user types in other applications.
"""

from __future__ import annotations

import logging
from typing import Callable, Mapping

log = logging.getLogger("villadion.hotkeys")

ALLOWED_HOTKEYS: tuple[str, ...] = tuple(f"f{i}" for i in range(1, 13)) + ("pause", "scroll_lock")

_DISPLAY_NAMES = {f"f{i}": f"F{i}" for i in range(1, 13)}
_DISPLAY_NAMES.update({"pause": "Pause", "scroll_lock": "Scroll Lock"})


def normalize_hotkey(value: str) -> str:
    """Normalize user input such as ``<F8>`` to ``f8``."""
    text = str(value or "").strip().lower()
    if text.startswith("<") and text.endswith(">"):
        text = text[1:-1]
    return text


def is_allowed_hotkey(value: str) -> bool:
    return normalize_hotkey(value) in ALLOWED_HOTKEYS


def display_hotkey(value: str) -> str:
    key = normalize_hotkey(value)
    return _DISPLAY_NAMES.get(key, key.upper() or "—")


class GlobalHotkeyManager:
    """Register global hotkeys and call Python callbacks from pynput's thread.

    ``start`` never raises. It returns ``(ok, message)`` so the UI can explain
    why global hotkeys are unavailable (for example on a headless system).
    """

    def __init__(self) -> None:
        self._listener = None
        self._bindings: dict[str, Callable[[], None]] = {}
        self.error = ""

    @property
    def active(self) -> bool:
        return self._listener is not None

    def start(self, bindings: Mapping[str, Callable[[], None]]) -> tuple[bool, str]:
        self.stop()
        clean: dict[str, Callable[[], None]] = {}
        seen: set[str] = set()
        for raw_key, callback in bindings.items():
            key = normalize_hotkey(raw_key)
            if key not in ALLOWED_HOTKEYS:
                self.error = f"Hotkey '{raw_key}' is not allowed. Use F1-F12, Pause or Scroll Lock."
                return False, self.error
            if key in seen:
                self.error = f"Hotkey {display_hotkey(key)} is assigned twice."
                return False, self.error
            seen.add(key)
            clean[key] = callback

        if not clean:
            self.error = ""
            return True, ""

        try:
            from pynput import keyboard  # imported lazily: needs a desktop session

            mapping: dict[str, Callable[[], None]] = {}
            for key, callback in clean.items():
                mapping[f"<{key}>"] = self._guard(key, callback)
            listener = keyboard.GlobalHotKeys(mapping)
            listener.daemon = True
            listener.start()
        except Exception as exc:
            self._listener = None
            self._bindings = {}
            self.error = f"Global hotkeys are unavailable: {exc}"
            log.warning("Could not register global hotkeys: %s", exc)
            return False, self.error

        self._listener = listener
        self._bindings = clean
        self.error = ""
        log.info("Global hotkeys active: %s", ", ".join(display_hotkey(k) for k in clean))
        return True, ""

    def _guard(self, key: str, callback: Callable[[], None]) -> Callable[[], None]:
        def wrapped() -> None:
            try:
                callback()
            except Exception:  # pragma: no cover - defensive, runs in listener thread
                log.exception("Hotkey callback failed for %s", key)

        return wrapped

    def stop(self) -> None:
        listener = self._listener
        self._listener = None
        self._bindings = {}
        if listener is not None:
            try:
                listener.stop()
            except Exception:
                pass
