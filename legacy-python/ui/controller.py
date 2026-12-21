"""Qt bridge around the pure-Python macro engine."""

from __future__ import annotations

from typing import Any

from PySide6.QtCore import QObject, Signal

from analytics.stats import StatsStore
from automation.backend import PyAutoGuiBackend
from image_detection.detector import ImageDetector
from macro_engine.engine import EngineListener, EngineState, MacroEngine, RunResult
from macro_engine.models import Macro


class EngineController(QObject, EngineListener):
    """Expose engine events as Qt signals (safe to emit from the worker thread)."""

    stateChanged = Signal(str)
    cycleCompleted = Signal(dict)
    runFinished = Signal(object)
    statusMessage = Signal(str, str)
    actionLogged = Signal(str)

    def __init__(self, cfg: Any, stats: StatsStore, parent: QObject | None = None) -> None:
        super().__init__(parent)
        self.cfg = cfg
        self.stats = stats
        self.backend = PyAutoGuiBackend()
        self.detector = ImageDetector(cfg.templates_dir)
        self.engine = MacroEngine(
            backend=self.backend,
            detector=self.detector,
            stats=stats,
            listener=self,
            settings_provider=lambda: self.cfg.settings,
        )

    # ------------------------------------------------------------------ listener
    def on_state_changed(self, state: EngineState) -> None:
        self.stateChanged.emit(state.value)

    def on_status(self, message: str, level: str = "info") -> None:
        self.statusMessage.emit(message, level)

    def on_action(self, message: str) -> None:
        self.actionLogged.emit(message)

    def on_cycle(self, info: dict[str, Any]) -> None:
        self.cycleCompleted.emit(info)

    def on_finished(self, result: RunResult) -> None:
        self.runFinished.emit(result)

    # ------------------------------------------------------------------ delegates
    @property
    def state(self) -> EngineState:
        return self.engine.state

    @property
    def is_active(self) -> bool:
        return self.engine.is_active

    def start(self, macro: Macro) -> tuple[bool, str]:
        return self.engine.start(macro)

    def toggle_pause(self) -> str | None:
        return self.engine.toggle_pause()

    def stop(self, reason: str = "Stopped by user.") -> bool:
        return self.engine.stop(reason)

    def emergency_stop(self) -> bool:
        return self.engine.emergency_stop()

    def shutdown(self, timeout: float = 3.0) -> bool:
        return self.engine.shutdown(timeout)

    def elapsed_seconds(self) -> float:
        return self.engine.elapsed_seconds

    def cycle_count(self) -> int:
        return self.engine.cycle_count

    def reload_stats(self) -> StatsStore:
        """Re-read statistics from disk (after a backup restore)."""
        self.stats = StatsStore(self.cfg.stats_path)
        self.engine._stats = self.stats  # engine shares the same store object
        return self.stats
