"""Core tests: settings, macros, storage, statistics, image matching and engine.

Run from the project folder::

    python -m unittest tests.test_core -v
"""

from __future__ import annotations

import copy
import json
import os
import random
import tempfile
import threading
import time
import unittest
from pathlib import Path
from unittest import mock

from analytics.stats import StatsStore
from automation.backend import RecordingBackend
from automation.fishing import build_fishing_macro, describe_fishing_steps
from config.defaults import default_settings, sanitize_settings
from config.manager import ConfigManager
from image_detection.detector import ImageDetectionError, ImageDetector, Match
from macro_engine.engine import EngineListener, EngineState, MacroEngine, RunResult
from macro_engine.errors import MacroImportError, MacroValidationError
from macro_engine.models import Macro, format_action_line, normalize_action
from macro_engine.repository import MacroRepository
from utils.focus import target_matches
from utils.formatting import format_clock, format_runtime, truncate
from utils.hotkeys import ALLOWED_HOTKEYS, display_hotkey, is_allowed_hotkey, normalize_hotkey
from utils.paths import get_app_data_dir

import numpy as np


# ---------------------------------------------------------------------- helpers
def wait_until(predicate, timeout: float = 5.0, interval: float = 0.01) -> bool:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if predicate():
            return True
        time.sleep(interval)
    return bool(predicate())


def make_macro(actions, repeat_count: int = 1, name: str = "Test Macro") -> Macro:
    return Macro.from_dict({"name": name, "repeat_count": repeat_count, "actions": actions})


def quick_settings(**overrides) -> dict:
    settings = default_settings()
    settings["safety"]["start_countdown_seconds"] = 0
    settings["safety"]["pause_on_focus_loss"] = False
    settings["automation"]["min_input_interval_ms"] = 0
    settings["automation"]["max_cycles_per_minute"] = 0
    settings["automation"]["detection_poll_interval_ms"] = 50
    settings["logging"]["verbose_actions"] = False
    for section, values in overrides.items():
        if isinstance(values, dict):
            settings[section].update(values)
        else:
            settings[section] = values
    return settings


class Collector(EngineListener):
    def __init__(self) -> None:
        self.lock = threading.Lock()
        self.states: list[str] = []
        self.statuses: list[tuple[str, str]] = []
        self.actions: list[str] = []
        self.cycles: list[dict] = []
        self.result: RunResult | None = None
        self.done = threading.Event()

    def on_state_changed(self, state: EngineState) -> None:
        with self.lock:
            self.states.append(state.value)

    def on_status(self, message: str, level: str = "info") -> None:
        with self.lock:
            self.statuses.append((message, level))

    def on_action(self, message: str) -> None:
        with self.lock:
            self.actions.append(message)

    def on_cycle(self, info: dict) -> None:
        with self.lock:
            self.cycles.append(dict(info))

    def on_finished(self, result: RunResult) -> None:
        self.result = result
        self.done.set()


class FakeDetector:
    def __init__(self, results: list[Match]) -> None:
        self.results = list(results)
        self.calls: list[str] = []

    def find(self, template_name: str, threshold: float, *, screen_rgb=None) -> Match:
        self.calls.append(template_name)
        if len(self.results) > 1:
            return self.results.pop(0)
        return self.results[0]


class FakeFocusGuard:
    def __init__(self, active: bool = True) -> None:
        self.available = True
        self.active = active

    def is_target_active(self, target: str) -> bool:
        return self.active


class FailingBackend(RecordingBackend):
    def press_key(self, key: str) -> None:
        super().press_key(key)
        raise RuntimeError("simulated input failure")


def run_engine(engine: MacroEngine, collector: Collector, macro: Macro, timeout: float = 6.0) -> RunResult:
    ok, message = engine.start(macro)
    assert ok, message
    assert collector.done.wait(timeout), "engine did not finish in time"
    assert collector.result is not None
    return collector.result


# ---------------------------------------------------------------------- settings
class SettingsTests(unittest.TestCase):
    def test_defaults_are_complete(self) -> None:
        settings = default_settings()
        self.assertEqual(settings["theme"], "navy")
        self.assertEqual(settings["hotkeys"]["emergency_stop"], "f8")
        self.assertEqual(settings["fishing"]["reel_key"], "1")
        self.assertEqual(settings["automation"]["min_input_interval_ms"], 120)

    def test_sanitize_clamp