"""Threaded macro execution engine.

The engine has no Qt dependency. It runs one macro in a single worker thread,
reports events to an :class:`EngineListener`, and never starts itself: a macro
runs only after :meth:`MacroEngine.start` is called by an explicit user action
or by a dedicated global control hotkey.

Safety behaviour:
* Every wait is interruptible by Stop, including holds and image polling.
* Pause freezes delays (they continue from where they stopped).
* Optional foreground-window guard pauses input when focus leaves the target.
* A start countdown gives the user time to switch to the game window.
* Rate limits cap input frequency and cycles per minute.
"""

from __future__ import annotations

import copy
import logging
import random
import threading
import time
from dataclasses import dataclass
from enum import Enum
from typing import Any, Callable, Protocol

from config.defaults import default_settings, utc_now_iso
from macro_engine.errors import MacroValidationError
from macro_engine.models import Macro
from utils.focus import FocusGuard
from utils.ratelimit import InputPacer

log = logging.getLogger("villadion.engine")


class EngineState(str, Enum):
    STOPPED = "stopped"
    STARTING = "starting"
    RUNNING = "running"
    PAUSED = "paused"


@dataclass
class RunResult:
    macro_id: str
    macro_name: str
    cycles: int
    status: str
    duration_seconds: float
    started_at: str
    ended_at: str
    cycle_limit: int = 0


class EngineListener:
    """Override the methods you need. All methods are optional."""

    def on_state_changed(self, state: EngineState) -> None:
        pass

    def on_status(self, message: str, level: str = "info") -> None:
        pass

    def on_action(self, message: str) -> None:
        pass

    def on_cycle(self, info: dict[str, Any]) -> None:
        pass

    def on_finished(self, result: RunResult) -> None:
        pass


class InputBackend(Protocol):
    def press_key(self, key: str) -> None: ...
    def key_down(self, key: str) -> None: ...
    def key_up(self, key: str) -> None: ...
    def click(self, button: str = "left", clicks: int = 1) -> None: ...


class Detector(Protocol):
    def find(self, template_name: str, threshold: float, *, screen_rgb: Any | None = None) -> Any: ...


class MacroEngine:
    """Run one validated macro at a time in a background worker thread."""

    def __init__(
        self,
        backend: InputBackend,
        detector: Detector,
        stats: Any | None = None,
        listener: EngineListener | None = None,
        settings_provider: Callable[[], dict[str, Any]] | None = None,
        focus_guard: Any | None = None,
        rng: random.Random | None = None,
    ) -> None:
        self._backend = backend
        self._detector = detector
        self._stats = stats
        self._listener = listener
        self._settings_provider = settings_provider or default_settings
        self._focus_guard = focus_guard if focus_guard is not None else FocusGuard()
        self._rng = rng or random.Random()

        self._cond = threading.Condition()
        self._thread: threading.Thread | None = None
        self._state = EngineState.STOPPED
        self._stop_requested = False
        self._stop_reason = "Stopped by user"
        self._paused = False
        self._pause_reason = ""
        self._active_macro: Macro | None = None
        self._pacer = InputPacer(0.12)

        self._run_started_mono: float | None = None
        self._run_started_iso = ""
        self._segment_start: float | None = None
        self._pause_started: float | None = None
        self._elapsed_accumulated = 0.0
        self._final_elapsed = 0.0

        self.cycle_count = 0
        self.last_status = "Idle — no macro has run yet."
        self.last_status_level = "info"
        self.start_delay_seconds = 0
        self.focus_guard_supported = bool(getattr(self._focus_guard, "available", False))

    # ------------------------------------------------------------------ properties
    @property
    def state(self) -> EngineState:
        with self._cond:
            return self._state

    @property
    def is_active(self) -> bool:
        with self._cond:
            return self._state != EngineState.STOPPED

    @property
    def active_macro(self) -> Macro | None:
        with self._cond:
            return self._active_macro

    @property
    def active_macro_name(self) -> str:
        with self._cond:
            return self._active_macro.name if self._active_macro is not None else ""

    @property
    def cycle_limit(self) -> int:
        with self._cond:
            return self._active_macro.repeat_count if self._active_macro is not None else 0

    @property
    def elapsed_seconds(self) -> float:
        with self._cond:
            if self._run_started_mono is None:
                return self._final_elapsed
            elapsed = self._elapsed_accumulated
            if self._pause_started is None and self._segment_start is not None:
                elapsed += time.monotonic() - self._segment_start
            return max(0.0, elapsed)

    # ------------------------------------------------------------------ controls
    def start(self, macro: Macro) -> tuple[bool, str]:
        """Start a macro. This is the only way to start automation."""
        try:
            clean = Macro.from_dict(macro.to_dict())
        except MacroValidationError as exc:
            return False, f"The macro is not valid: {exc}"
        try:
            settings = copy.deepcopy(self._settings_provider())
            if not isinstance(settings, dict):
                raise TypeError("settings are not an object")
        except Exception as exc:
            return False, f"Could not read settings: {exc}"

        with self._cond:
            if self._state != EngineState.STOPPED:
                return False, "A macro is already active. Stop it first."
            if self._thread is not None and self._thread.is_alive():
                return False, "The previous macro is still stopping. Try again in a moment."
            now = time.monotonic()
            self._stop_requested = False
            self._stop_reason = "Stopped by user"
            self._paused = False
            self._pause_reason = ""
            self._active_macro = clean
            self.cycle_count = 0
            self._run_started_mono = now
            self._run_started_iso = utc_now_iso()
            self._segment_start = now
            self._pause_started = None
            self._elapsed_accumulated = 0.0
            self._final_elapsed = 0.0
            self._state = EngineState.STARTING
            self.last_status = "Starting…"
            self.last_status_level = "info"
            self.start_delay_seconds = max(0, int(settings.get("safety", {}).get("start_countdown_seconds", 0)))
            thread = threading.Thread(target=self._run, args=(clean, settings), name="VilladionEngine", daemon=True)
            self._thread = thread

        self._emit("on_state_changed", EngineState.STARTING)
        try:
            thread.start()
        except Exception as exc:
            with self._cond:
                self._thread = None
                self._state = EngineState.STOPPED
                self._run_started_mono = None
            self._emit("on_state_changed", EngineState.STOPPED)
            return False, f"Could not start the worker thread: {exc}"
        return True, ""

    def pause(self, reason: str | None = None) -> bool:
        with self._cond:
            if self._state != EngineState.RUNNING:
                return False
            self._paused = True
            self._pause_reason = reason or "Paused by user."
            self._state = EngineState.PAUSED
            self._accumulate_locked()
            self._cond.notify_all()
            message = self._pause_reason
        self._emit("on_state_changed", EngineState.PAUSED)
        self._emit_status(message, "warning" if reason else "info")
        return True

    def resume(self) -> bool:
        with self._cond:
            if self._state != EngineState.PAUSED:
                return False
            self._paused = False
            self._pause_reason = ""
            self._state = EngineState.RUNNING
            self._pause_started = None
            self._segment_start = time.monotonic()
            self._cond.notify_all()
        self._emit("on_state_changed", EngineState.RUNNING)
        self._emit_status("Resumed.", "info")
        return True

    def toggle_pause(self) -> str | None:
        with self._cond:
            state = self._state
        if state == EngineState.RUNNING:
            return "paused" if self.pause() else None
        if state == EngineState.PAUSED:
            return "resumed" if self.resume() else None
        return None

    def stop(self, reason: str = "Stopped by user.") -> bool:
        with self._cond:
            if self._state == EngineState.STOPPED:
                return False
            if not self._stop_requested:
                self._stop_reason = reason
            self._stop_requested = True
            self._cond.notify_all()
        return True

    def emergency_stop(self) -> bool:
        return self.stop("Emergency stop activated.")

    def shutdown(self, timeout: float = 3.0) -> bool:
        """Stop the worker and wait for it to finish (used when closing the app)."""
        self.stop("Stopped: application closing.")
        with self._cond:
            thread = self._thread
        if thread is not None and thread.is_alive():
            thread.join(timeout=timeout)
            return not thread.is_alive()
        return True

    # ------------------------------------------------------------------ waiting
    def _accumulate_locked(self) -> None:
        if self._run_started_mono is not None and self._pause_started is None and self._segment_start is not None:
            now = time.monotonic()
            self._elapsed_accumulated += now - self._segment_start
            self._pause_started = now

    def _sleep(self, seconds: float) -> bool:
        """Sleep for ``seconds`` of active time.

        Returns False when Stop is requested. Time spent paused does not count
        against the delay. Pause and Stop wake the wait immediately.
        """
        end = time.monotonic() + max(0.0, float(seconds))
        with self._cond:
            while True:
                if self._stop_requested:
                    return False
                if self._paused:
                    paused_at = time.monotonic()
                    self._cond.wait()
                    end += time.monotonic() - paused_at
                    continue
                remaining = end - time.monotonic()
                if remaining <= 0:
                    return True
                self._cond.wait(remaining)

    def _checkpoint(self) -> bool:
        """Pause here while paused; return False when Stop is requested."""
        return self._sleep(0.0)

    # ------------------------------------------------------------------ worker
    def _run(self, macro: Macro, settings: dict[str, Any]) -> None:
        final_status = "Completed"
        final_level = "success"
        override = ""
        try:
            countdown = max(0, int(settings.get("safety", {}).get("start_countdown_seconds", 0)))
            for remaining in range(countdown, 0, -1):
                self._emit_status(f"Starting in {remaining} s — switch to the game window.", "info")
                if not self._sleep(1.0):
                    raise _AbortRun()
            if not self._checkpoint():
                raise _AbortRun()

            with self._cond:
                if self._stop_requested:
                    raise _AbortRun()
                self._state = EngineState.RUNNING
            self._emit("on_state_changed", EngineState.RUNNING)
            self._emit_status(f"Running '{macro.name}'.", "info")

            safety = settings.get("safety", {})
            focus_enabled = bool(safety.get("pause_on_focus_loss", True))
            target = str(safety.get("target_window_title", "")).strip()
            if focus_enabled and target and not bool(getattr(self._focus_guard, "available", False)):
                self._emit_status(
                    "Window focus guard is not available on this system. Input is not limited to a target window.",
                    "warning",
                )

            automation = settings.get("automation", {})
            self._pacer.min_interval_seconds = max(0.0, float(automation.get("min_input_interval_ms", 0)) / 1000.0)
            self._pacer.reset()
            max_cpm = max(0, int(automation.get("max_cycles_per_minute", 0)))
            min_cycle_gap = 60.0 / max_cpm if max_cpm > 0 else 0.0
            poll_seconds = max(0.05, float(automation.get("detection_poll_interval_ms", 250)) / 1000.0)
            verbose = bool(settings.get("logging", {}).get("verbose_actions", True))

            repeat = macro.repeat_count
            last_cycle_start: float | None = None
            while True:
                if repeat != 0 and self.cycle_count >= repeat:
                    break
                if last_cycle_start is not None and min_cycle_gap > 0:
                    gap = min_cycle_gap - (time.monotonic() - last_cycle_start)
                    if gap > 0 and not self._sleep(gap):
                        break
                if not self._checkpoint():
                    break
                last_cycle_start = time.monotonic()
                outcome = self._execute_actions(macro.actions, settings, poll_seconds, verbose)
                if outcome == "aborted":
                    break
                if outcome in ("stop_action", "image_missing"):
                    override = outcome
                    break

                self.cycle_count += 1
                if self._stats is not None:
                    try:
                        self._stats.record_cycle(macro.id, macro.name)
                    except Exception:
                        log.exception("Could not record cycle in statistics")
                self._emit(
                    "on_cycle",
                    {
                        "macro_id": macro.id,
                        "macro_name": macro.name,
                        "cycle": self.cycle_count,
                        "limit": repeat,
                        "status": "Cycle complete",
                    },
                )

            if self._stop_requested:
                final_status = self._stop_reason or "Stopped by user."
            elif override == "stop_action":
                final_status = "Stopped by Stop action."
            elif override == "image_missing":
                final_status = "Stopped: image condition not met."
            else:
                final_status = "Completed."

        except _AbortRun:
            final_status = (self._stop_reason if self._stop_requested else "Stopped by user.") or "Stopped by user."
        except Exception as exc:
            final_status = f"Error: {exc}"
            final_level = "error"
            log.exception("Macro '%s' failed", macro.name)
            self._emit_status final_status, "error")
        finally:
            self._finish(macro, final_status, final_level)

    def _finish(self, macro: Macro, status: str, level: str) -> None:
        with self._cond:
            if self._run_started_mono is not None and self._pause_started is None and self._segment_start is not None:
                self._elapsed_accumulated += time.monotonic() - self._segment_start
            self._final_elapsed = max(0.0, self._elapsed_accumulated)
            self._run_started_mono = None
            self._segment_start = None
            self._pause_started = None
            self._paused = False
            self._state = EngineState.STOPPED
            self.last_status = status
            self.last_status_level = level
            cycles = self.cycle_count
            elapsed = self._final_elapsed
            started = self._run_started_iso"
            self._thread = None
        ended = utc_now_iso()
        result = RunResult(
            macro_id=macro.id,
            macro_name=macro.name,
            cycles=cycles,
            status=status,
            duration_seconds=elapsed,
            started_at=started,
            ended_at=ended,
            cycle_limit=macro.repeat_count,
        )
        if self._stats is not None:
            try:
                self._stats.record_session(macro.id, macro.name, cycles, elapsed, status, started, ended)
            except Exception:
                log.exception("Could not record session in statistics")
        self._emit_status(status, level)
        self._emit("on_state_changed", EngineState.STOPPED)
        self._emit("on_finished", result)

    # ------------------------------------------------------------------ actions
    def _execute_actions(
        self, actions: list[dict[str, Any]], settings: dict[str, Any], poll_seconds: float, verbose: bool
    ) -> str:
        index = 0
        total = len(actions)
        while index < total:
            if not self._checkpoint():
                return "aborted"
            action = actions[index]
            action_type = action.get("type", "")
            params = action.get("params", {}) or {}

            if action_type == "repeat":
                if index + 1 >= total:
                    raise RuntimeError("Repeat action has no following action.")
                count = int(params.get("count", 1))
                if verbose:
                    self._emit_action(f"Repeat next action ×{count}.")
                for _ in range(count):
                    outcome = self._execute_single(actions[index + 1], settings, verbose)
                    if outcome != "ok":
                        return outcome
                index += 2

            elif action_type == "image_condition":
                outcome, skip = self._execute_image_condition(params, settings, poll_seconds, verbose)
                if outcome != "ok":
                    return outcome
                index += 2 if skip else 1

            else:
                outcome = self._execute_single(action, settings, verbose)
                if outcome != "ok":
                    return outcome
                index += 1
        return "ok"

    def _execute_single(self, action: dict[str, Any], settings: dict[str, Any], verbose: bool) -> str:
        action_type = action.get("type", "")
        params = action.get("params", {}) or {}

        if action_type == "stop":
            if verbose:
                self._emit_action("Stop action reached.")
            return "stop_action"

        if action_type == "wait":
            low = float(params.get("min_seconds", 0.0))
            high = float(params.get("max_seconds", low))
            duration = self._rng.uniform(low, high) if high > low else low
            if verbose:
                self._emit_action(f"Wait {duration:.2f} s.")
            return "ok" if self._sleep(duration) else "aborted"

        if action_type == "key":
            if not self._await_input_ready(settings):
                return "aborted"
            key = str(params.get("key", ""))
            mode = params.get("mode", "tap")
            if mode == "hold":
                low = float(params.get("duration_min", 0.5))
                high = float(params.get("duration_max", low))
                duration = self._rng.uniform(low, high) if high > low else low
                if verbose:
                    self._emit_action(f"Hold key [{key}] for {duration:.2f} s.")
                self._pacer.mark()
                self._backend.key_down(key)
                try:
                    held = self._sleep(duration)
                finally:
                    self._backend.key_up(key)
                    self._pacer.mark()
                return "ok" if held else "aborted"
            everbose:
                self._emit_action(f"Tap key [{key}].")
            self._backend.press_key(key)
            self._pacer.mark()
            return "ok"

        if action_type == "mouse_click":
            if not self._await_input_ready(settings):
                return "aborted"
            button = str(params.get("button", "left"))
            clicks = int(params.get("clicks", 1))
            if verbose:
                self._emit_action(f"Click {button} button ×{clicks} at the current cursor.")
            self._backend.click(ooton, clicks)
            self._pacer.mark()
            return "ok"

        raise RuntimeError(f"Unsupported action type '{action_type}'.")

    def _execute_image_condition((
        self, params: dict[str, Any], settings: dict[str, Any], poll_seconds: float, verbose: bool
    ) -> tuple[str, bool]:
        template = str(params.get("template", ""))
        threshold = float(params.get("threshold", 0.82))
        timeout = max(0.0, float(params.get("timeout_seconds", 5.0)))
        if verbose:
            self._emit_action(
                f"Look for image '
{emplate}' (threshold {threshold * 100:.0f}%, timeout {timeout:g} s)."
            )
        remaining = timeout
        while True:
            if not self._checkpoint():
                return "aborted", False
            match = self._detector.find(template, threshold)
            if match.found:
                if verbose:
                    self._emit_action(
                        f"Image '
{emplate}' found ({match.score_percent}%)."
                    )
                if params.get("on_found") == "click":
                    if not self._await_input_ready(settings):
                        return "aborted", False
                    if verbose:
                        self._emit_action("Click the matched image.")
                    self._backend.click("left", 1)
                    self._pacer.mark()
                return "ok", False
            if remaining <= 0:
                break
            step = min(poll_seconds, remaining)
            if not self._sleep(step):
                return "aborted", False
            remaining -= step

        if verbose:
            self._emit_action(f"Image '{template}' was not found within {timeout:g} s.")
        if params.get("on_not_found") == "skip_next":
            return "ok", True
        return "image_missing", False

    def _await_input_ready(self, settings: dict[str, Any]) -> bool:
        """Wait for the focus guard, then for the input rate limit."""
        if not self._await_focus(settings):
            return False
        delay = self._pacer.delay_before_next()
        if delay > 0 and not self._sleep(delay):
            return False
        # Focus can change while waiting for the pacer; check again right before input.
        return self._await_focus(settings)

    def _await_focus(self, settings: dict[str, Any]) -> bool:
        safety = settings.get("safety", {})
        if not bool(safety.get("pause_on_focus_loss", True)):
            return self._checkpoint()
        target = str(safety.get("target_window_title", "")).strip()
        if not target or not bool(getattr(self._focus_guard, "available", False)):
            return self._checkpoint()
        while True:
            if not self._checkpoint():
                return False
            try:
                active = bool(self._focus_guard.is_target_active(target))
            except Exception:
                log.exception("Focus guard failed; continuing without it")
                return True
            if active:
                return True
            self._auto_pause(f"Paused: the '{target}' window is not in focus.")

    def _auto_pause(self, message: str) -> None:
        with self._cond:
            if self._paused or self._stop_requested:
                return
            self._paused = True
            self._pause_reason = message
            self._state = EngineState.PAUSED
            self._accumulate_locked()
            self._cond.notify_all()
        self._emit("on_state_changed", EngineState.PAUSED)
        self._emit_status(message, "warning")

    # ------------------------------------------------------------------ events
    def _emit(self, method: str, *args: Any) -> None:
        listener = self._listener
        if listener is None:
            return
        try:
            getattr(listener, method)(*args)
        except Exception:
            log.exception("Engine listener failed in %s", method)

    def _emit_action(self, message: str) -> None:
        self._emit("on_action", message)

    def _emit_status(self, message: str, level: str = "info") -> None:
        """Record the latest status and send it to the listener."""
        with self._cond:
            self.last_status = message
            self.last_status_level = level
        self._emit("on_status", message, level)


class _AbortRun(Exception):
    """Internal signal used to leave the run loop after a stop request."""
