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

    def test_sanitize_clamps_and_repairs(self) -> None:
        raw = {
            "theme": "neon",
            "hotkeys": {"emergency_stop": "f8", "stop_macro": "f8", "pause_resume": "x"},
            "automation": {"min_input_interval_ms": -50, "max_cycles_per_minute": 999999, "detection_poll_interval_ms": 1},
            "safety": {"start_countdown_seconds": 99, "pause_on_focus_loss": "no", "target_window_title": "  Roblox  "},
            "fishing": {
                "cast_key": "bad key!",
                "reel_key": "e",
                "cast_delay_min": 4.0,
                "cast_delay_max": 2.0,
                "reel_hold_min": 0,
                "reel_hold_max": 5000,
                "cycle_delay_min": "oops",
                "cycle_delay_max": 1.0,
                "randomize": 1,
                "repeat_count": -3,
            },
            "image_detection": {"threshold": 5, "timeout_seconds": -1, "show_preview": "off", "test_poll_interval_ms": 1},
            "logging": {"level": "LOUD", "file_logging": 0, "max_file_mb": 0, "backup_count": 100, "verbose_actions": "no"},
            "startup": {"backup_on_launch": False, "unknown": True},
            "unknown_section": {"x": 1},
        }
        clean = sanitize_settings(raw)
        self.assertEqual(clean["theme"], "navy")
        self.assertEqual(clean["hotkeys"]["emergency_stop"], "f8")
        self.assertEqual(len(set(clean["hotkeys"].values())), 3)
        self.assertNotIn(clean["hotkeys"]["stop_macro"], ("f8", "x"))
        self.assertEqual(clean["automation"]["min_input_interval_ms"], 0)
        self.assertEqual(clean["automation"]["max_cycles_per_minute"], 3600)
        self.assertEqual(clean["automation"]["detection_poll_interval_ms"], 50)
        self.assertEqual(clean["safety"]["start_countdown_seconds"], 10)
        self.assertFalse(clean["safety"]["pause_on_focus_loss"])
        self.assertEqual(clean["safety"]["target_window_title"], "Roblox")
        self.assertEqual(clean["fishing"]["cast_key"], "1")
        self.assertEqual(clean["fishing"]["reel_key"], "e")
        self.assertEqual((clean["fishing"]["cast_delay_min"], clean["fishing"]["cast_delay_max"]), (2.0, 4.0))
        self.assertEqual(clean["fishing"]["reel_hold_max"], 600.0)
        self.assertEqual(clean["fishing"]["cycle_delay_min"], 0.8)
        self.assertEqual(clean["fishing"]["repeat_count"], 0)
        self.assertTrue(clean["fishing"]["randomize"])
        self.assertEqual(clean["image_detection"]["threshold"], 0.99)
        self.assertEqual(clean["image_detection"]["timeout_seconds"], 0.0)
        self.assertFalse(clean["image_detection"]["show_preview"])
        self.assertEqual(clean["image_detection"]["test_poll_interval_ms"], 50)
        self.assertEqual(clean["logging"]["level"], "INFO")
        self.assertEqual(clean["logging"]["max_file_mb"], 1)
        self.assertEqual(clean["logging"]["backup_count"], 20)
        self.assertFalse(clean["logging"]["file_logging"])
        self.assertFalse(clean["startup"]["backup_on_launch"])
        self.assertNotIn("unknown_section", clean)
        self.assertNotIn("unknown", clean["startup"])

    def test_sanitize_handles_garbage(self) -> None:
        clean = sanitize_settings("not a dict")
        self.assertEqual(clean, default_settings())
        clean = sanitize_settings({"fishing": [], "hotkeys": None, "ui": {"last_page": "Nope"}})
        self.assertEqual(clean["ui"]["last_page"], "Dashboard")
        self.assertEqual(clean["fishing"]["cast_key"], "1")

    def test_hotkey_helpers(self) -> None:
        self.assertEqual(normalize_hotkey("<F8>"), "f8")
        self.assertEqual(display_hotkey("scroll_lock"), "Scroll Lock")
        self.assertTrue(is_allowed_hotkey("f12"))
        self.assertFalse(is_allowed_hotkey("a"))
        self.assertIn("pause", ALLOWED_HOTKEYS)

    def test_focus_matching(self) -> None:
        self.assertTrue(target_matches("Roblox", "Roblox"))
        self.assertTrue(target_matches("Roblox Player", "roblox"))
        self.assertFalse(target_matches("Notepad", "Roblox"))
        self.assertFalse(target_matches(None, "Roblox"))
        self.assertTrue(target_matches("Anything", "  "))

    def test_formatting(self) -> None:
        self.assertEqual(format_clock(3661.9), "01:01:01")
        self.assertEqual(format_runtime(45), "45s")
        self.assertEqual(format_runtime(125), "2m 05s")
        self.assertEqual(format_runtime(7200), "2h 00m")
        self.assertEqual(truncate("abcdef", 4), "abc…")


# ---------------------------------------------------------------------- macro model
class MacroModelTests(unittest.TestCase):
    def test_valid_actions_round_trip(self) -> None:
        actions = [
            {"type": "key", "params": {"key": "1", "mode": "tap"}},
            {"type": "key", "params": {"key": "space", "mode": "hold", "duration_min": 0.5, "duration_max": 1.0}},
            {"type": "mouse_click", "params": {"button": "left", "clicks": 2}},
            {"type": "wait", "params": {"min_seconds": 0.2, "max_seconds": 0.4}},
            {"type": "image_condition", "params": {"template": "bite.png", "threshold": 0.8, "timeout_seconds": 2, "on_found": "click", "on_not_found": "skip_next"}},
            {"type": "repeat", "params": {"count": 3}},
            {"type": "stop", "params": {}},
        ]
        macro = make_macro(actions, repeat_count=0, name="  Round Trip  ")
        self.assertEqual(macro.name, "Round Trip")
        self.assertTrue(macro.is_unlimited)
        self.assertEqual(len(macro.actions), len(actions))
        self.assertEqual(Macro.from_dict(macro.to_dict()).to_dict(), macro.to_dict())
        for index, action in enumerate(macro.actions):
            self.assertTrue(format_action_line(index, action))

    def test_validation_errors(self) -> None:
        bad_cases = [
            {"name": "", "actions": [{"type": "stop", "params": {}}]},
            {"name": "x", "actions": []},
            {"name": "x", "repeat_count": -1, "actions": [{"type": "stop", "params": {}}]},
            {"name": "x", "actions": [{"type": "teleport", "params": {}}]},
            {"name": "x", "actions": [{"type": "key", "params": {"key": "bad key"}}]},
            {"name": "x", "actions": [{"type": "key", "params": {"key": "a", "mode": "hold", "duration_min": 2, "duration_max": 1}}]},
            {"name": "x", "actions": [{"type": "wait", "params": {"min_seconds": 2, "max_seconds": 1}}]},
            {"name": "x", "actions": [{"type": "mouse_click", "params": {"button": "laser"}}]},
            {"name": "x", "actions": [{"type": "repeat", "params": {"count": 2}}]},
            {"name": "x", "actions": [{"type": "repeat", "params": {"count": 0}}, {"type": "key", "params": {"key": "a"}}]},
            {"name": "x", "actions": [{"type": "image_condition", "params": {"template": "x.png", "on_not_found": "skip_next"}}]},
            {"name": "x", "actions": [{"type": "image_condition", "params": {"template": "../x.png"}}, {"type": "stop", "params": {}}]},
            {"name": "x", "actions": [{"type": "image_condition", "params": {"template": "x.png", "threshold": 0.1}}, {"type": "stop", "params": {}}]},
            {"name": "x", "actions": [{"type": "image_condition", "params": {"template": "x.png", "on_found": "explode"}}, {"type": "stop", "params": {}}]},
        ]
        for data in bad_cases:
            with self.subTest(data=data):
                with self.assertRaises(MacroValidationError):
                    Macro.from_dict(data)

    def test_repeat_must_precede_simple_action(self) -> None:
        with self.assertRaises(MacroValidationError):
            make_macro([
                {"type": "image_condition", "params": {"template": "a.png", "on_not_found": "stop"}},
                {"type": "repeat", "params": {"count": 2}},
                {"type": "image_condition", "params": {"template": "b.png", "on_not_found": "stop"}},
            ])
        # Image condition followed by Repeat is allowed; skip_next then skips the repeat block.
        macro = make_macro([
            {"type": "image_condition", "params": {"template": "a.png", "on_not_found": "skip_next"}},
            {"type": "repeat", "params": {"count": 2}},
            {"type": "key", "params": {"key": "a"}},
        ])
        self.assertEqual(len(macro.actions), 3)

    def test_action_normalization_shape(self) -> None:
        action = normalize_action({"type": "wait", "params": {"min_seconds": 1, "max_seconds": 2}})
        self.assertEqual(action, {"type": "wait", "params": {"min_seconds": 1.0, "max_seconds": 2.0}})
        self.assertEqual(normalize_action({"type": "stop"}), {"type": "stop", "params": {}})

    def test_fishing_builder(self) -> None:
        config = default_settings()["fishing"]
        macro = build_fishing_macro(config)
        self.assertEqual(macro.repeat_count, 0)
        self.assertEqual([a["type"] for a in macro.actions], ["key", "wait", "key", "wait"])
        self.assertEqual(macro.actions[2]["params"]["mode"], "hold")
        self.assertGreater(macro.actions[1]["params"]["max_seconds"], macro.actions[1]["params"]["min_seconds"])
        fixed = copy.deepcopy(config)
        fixed["randomize"] = False
        macro = build_fishing_macro(fixed)
        self.assertEqual(macro.actions[1]["params"]["min_seconds"], macro.actions[1]["params"]["max_seconds"])
        steps = describe_fishing_steps(config, lambda key: key.upper())
        self.assertEqual(len(steps), 4)
        self.assertIn("1.50–2.50 s", steps[1][1])


# ---------------------------------------------------------------------- repository / config
class RepositoryTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def test_seed_only_once(self) -> None:
        repo = MacroRepository(self.root / "macros", seed=True)
        macros = repo.list_macros()
        self.assertEqual(len(macros), 2)
        repo2 = MacroRepository(self.root / "macros", seed=True)
        self.assertEqual(len(repo2.list_macros()), 2)
        for macro in macros:
            repo2.delete(macro.id)
        repo3 = MacroRepository(self.root / "macros", seed=True)
        self.assertEqual(repo3.list_macros(), [])

    def test_crud_duplicate_export_import(self) -> None:
        repo = MacroRepository(self.root / "macros")
        macro = repo.save(Macro.create("My Macro", "desc", 2, [{"type": "stop", "params": {}}]))
        self.assertEqual(repo.get(macro.id).name, "My Macro")
        self.assertEqual(len(repo.list_macros()), 1)

        copy1 = repo.duplicate(macro.id)
        self.assertNotEqual(copy1.id, macro.id)
        self.assertEqual(copy1.name, "My Macro (copy)")
        copy2 = repo.duplicate(macro.id)
        self.assertEqual(copy2.name, "My Macro (copy) 2")

        export_path = repo.export_macros([macro.id, copy1.id], self.root / "pack.json")
        payload = json.loads(export_path.read_text(encoding="utf-8"))
        self.assertEqual(payload["schema"], "villadion-macro-export/v1")
        self.assertEqual(len(payload["macros"]), 2)

        (self.root / "macros").joinpath(f"{macro.id}.json").unlink()
        (self.root / "macros").joinpath(f"{copy1.id}.json").unlink()
        (self.root / "macros").joinpath(f"{copy2.id}.json").unlink()
        imported = repo.import_macros(export_path)
        self.assertEqual(len(imported), 2)
        self.assertEqual(len(repo.list_macros()), 2)
        names = [m.name for m in imported]
        self.assertIn("My Macro", names)
        self.assertIn("My Macro (copy)", names)

        single = self.root / "single.json"
        single.write_text(json.dumps(macro.to_dict()), encoding="utf-8")
        imported_single = repo.import_macros(single)
        self.assertEqual(imported_single[0].name, "My Macro (copy) 2")

        raw_list = self.root / "list.json"
        raw_list.write_text(json.dumps([macro.to_dict(), copy1.to_dict()]), encoding="utf-8")
        self.assertEqual(len(repo.import_macros(raw_list)), 2)

        repo.delete(imported_single[0].id)
        with self.assertRaises(Exception):
            repo.get(imported_single[0].id)

    def test_import_errors(self) -> None:
        repo = MacroRepository(self.root / "macros")
        bad_json = self.root / "bad.json"
        bad_json.write_text("{not json", encoding="utf-8")
        with self.assertRaises(MacroImportError):
            repo.import_macros(bad_json)
        bad_shape = self.root / "shape.json"
        bad_shape.write_text(json.dumps({"hello": "world"}), encoding="utf-8")
        with self.assertRaises(MacroImportError):
            repo.import_macros(bad_shape)
        bad_macro = self.root / "bad_macro.json"
        bad_macro.write_text(json.dumps({"name": "Bad", "actions": []}), encoding="utf-8")
        with self.assertRaises(MacroImportError):
            repo.import_macros(bad_macro)
        empty = self.root / "empty.json"
        empty.write_text(json.dumps({"macros": []}), encoding="utf-8")
        with self.assertRaises(MacroImportError):
            repo.import_macros(empty)
        with self.assertRaises(MacroImportError):
            repo.import_macros(self.root / "missing.json")

    def test_invalid_macro_file_is_skipped(self) -> None:
        repo = MacroRepository(self.root / "macros")
        (self.root / "macros" / "broken.json").write_text('{"name": ""}', encoding="utf-8")
        repo.save(Macro.create("Good", actions=[{"type": "stop", "params": {}}]))
        self.assertEqual([m.name for m in repo.list_macros()], ["Good"])

    def test_legacy_schema_is_accepted_and_upgraded(self) -> None:
        legacy = {
            "schema": "fisch-macro/v1",
            "name": "Old Macro",
            "actions": [{"type": "stop", "params": {}}],
        }
        macro = Macro.from_dict(legacy)
        self.assertEqual(macro.to_dict()["schema"], "villadion-macro/v1")
        legacy_file = self.root / "legacy.json"
        legacy_file.write_text(json.dumps(legacy), encoding="utf-8")
        imported = MacroRepository(self.root / "macros").import_macros(legacy_file)
        self.assertEqual(imported[0].name, "Old Macro")
        self.assertEqual(imported[0].to_dict()["schema"], "villadion-macro/v1")

    def test_example_files_import(self) -> None:
        examples_dir = Path(__file__).resolve().parents[1] / "examples"
        files = sorted(examples_dir.glob("*.json"))
        self.assertGreaterEqual(len(files), 2)
        repo = MacroRepository(self.root / "macros")
        for path in files:
            with self.subTest(example=path.name):
                imported = repo.import_macros(path)
                self.assertEqual(len(imported), 1)
                self.assertTrue(imported[0].actions)
        wait_example = next(m for m in repo.list_macros() if "Bite Alert" in m.name)
        condition = next(a for a in wait_example.actions if a["type"] == "image_condition")
        self.assertEqual(condition["params"]["on_found"], "click")
        self.assertEqual(condition["params"]["on_not_found"], "stop")


class ConfigManagerTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def test_fresh_install_and_reload(self) -> None:
        cfg = ConfigManager(self.root / "data")
        self.assertTrue(cfg.settings_path.exists())
        self.assertEqual(len(cfg.macros.list_macros()), 2)
        for folder in (cfg.macros_dir, cfg.templates_dir, cfg.backups_dir, cfg.logs_dir):
            self.assertTrue(folder.is_dir())
        new_settings = copy.deepcopy(cfg.settings)
        new_settings["theme"] = "midnight"
        cfg.save_settings(new_settings)
        cfg2 = ConfigManager(self.root / "data")
        self.assertEqual(cfg2.settings["theme"], "midnight")

    def test_corrupt_settings_are_backed_up(self) -> None:
        cfg = ConfigManager(self.root / "data")
        cfg.settings_path.write_text("{broken", encoding="utf-8")
        cfg2 = ConfigManager(self.root / "data")
        self.assertEqual(cfg2.settings["theme"], "navy")
        self.assertEqual(len(list(cfg2.backups_dir.glob("corrupt_settings_*.json"))), 1)

    def test_backup_and_restore_round_trip(self) -> None:
        cfg = ConfigManager(self.root / "data")
        changed = copy.deepcopy(cfg.settings)
        changed["theme"] = "midnight"
        changed["fishing"]["cast_key"] = "q"
        cfg.save_settings(changed)
        macro = cfg.macros.save(Macro.create("Backup Macro", "keep me", 3, [{"type": "stop", "params": {}}]))
        stats = StatsStore(cfg.stats_path)
        stats.record_cycle(macro.id, macro.name)
        stats.record_session(macro.id, macro.name, 1, 4.0, "Completed.")
        template = cfg.templates_dir / "bite.png"
        template.write_bytes(b"fake-png-bytes")

        backup = cfg.create_backup("test")
        self.assertTrue(backup.exists())
        self.assertTrue(backup.name.startswith("villadion_test_"))

        # Mutate everything.
        mutated = copy.deepcopy(cfg.settings)
        mutated["theme"] = "graphite"
        mutated["fishing"]["cast_key"] = "z"
        cfg.save_settings(mutated)
        cfg.macros.delete(macro.id)
        template.write_bytes(b"changed")
        StatsStore(cfg.stats_path).reset()

        restored = cfg.restore_backup(backup)
        self.assertEqual(restored["theme"], "midnight")
        self.assertEqual(cfg.settings["fishing"]["cast_key"], "q")
        self.assertEqual(cfg.macros.get(macro.id).name, "Backup Macro")
        self.assertEqual(template.read_bytes(), b"fake-png-bytes")
        self.assertEqual(StatsStore(cfg.stats_path).total_cycles, 1)
        self.assertTrue(any(p.name.startswith("villadion_pre_restore_") for p in cfg.backups_dir.glob("*.zip")))
        self.assertGreaterEqual(len(cfg.list_backups()), 2)

    def test_restore_rejects_unsafe_archive(self) -> None:
        import zipfile

        cfg = ConfigManager(self.root / "data")
        evil = cfg.backups_dir / "evil.zip"
        with zipfile.ZipFile(evil, "w") as archive:
            archive.writestr("../outside.txt", "bad")
        settings_before = copy.deepcopy(cfg.settings)
        with self.assertRaises(ValueError):
            cfg.restore_backup(evil)
        self.assertEqual(cfg.settings, settings_before)

        not_zip = cfg.backups_dir / "not_zip.zip"
        not_zip.write_text("hello", encoding="utf-8")
        with self.assertRaises(ValueError):
            cfg.restore_backup(not_zip)

    def test_backup_pruning(self) -> None:
        cfg = ConfigManager(self.root / "data")
        for index in range(12):
            path = cfg.backups_dir / f"villadion_old_{index:02d}.zip"
            path.write_bytes(b"x")
            time.sleep(0.002)
        cfg._prune_backups()
        self.assertEqual(len(cfg.list_backups()), 10)

    def test_legacy_backups_stay_listed(self) -> None:
        cfg = ConfigManager(self.root / "data")
        old = cfg.backups_dir / "fisch_macro_launch_20260101_000000.zip"
        old.write_bytes(b"x")
        new = cfg.create_backup("manual")
        names = [p.name for p in cfg.list_backups()]
        self.assertIn(old.name, names)
        self.assertIn(new.name, names)


class DataFolderTests(unittest.TestCase):
    def test_legacy_data_folder_is_copied_to_new_name(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            legacy = base / "FischMacro"
            (legacy / "macros").mkdir(parents=True)
            (legacy / "settings.json").write_text('{"theme": "midnight"}', encoding="utf-8")
            (legacy / "macros" / "m.json").write_text("{}", encoding="utf-8")
            env = {
                "APPDATA": str(base),
                "XDG_DATA_HOME": str(base),
                "HOME": str(base),
                "VILLADION_DATA_DIR": "",
                "FISCH_MACRO_DATA_DIR": "",
            }
            with mock.patch.dict(os.environ, env, clear=False):
                data_dir = get_app_data_dir()
            self.assertEqual(data_dir, (base / "VILLADION").resolve())
            self.assertTrue((base / "VILLADION" / "settings.json").is_file())
            self.assertTrue((base / "VILLADION" / "macros" / "m.json").is_file())
            # The old folder stays unchanged as a fallback copy.
            self.assertTrue((legacy / "settings.json").is_file())

            # Existing new data is never overwritten by the legacy copy.
            (base / "VILLADION" / "settings.json").write_text('{"theme": "graphite"}', encoding="utf-8")
            with mock.patch.dict(os.environ, env, clear=False):
                again = get_app_data_dir()
            self.assertEqual(again, (base / "VILLADION").resolve())
            self.assertEqual((base / "VILLADION" / "settings.json").read_text(encoding="utf-8"), '{"theme": "graphite"}')

    def test_data_dir_environment_overrides(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            new_dir = base / "new"
            old_dir = base / "old"
            with mock.patch.dict(
                os.environ,
                {"VILLADION_DATA_DIR": str(new_dir), "FISCH_MACRO_DATA_DIR": str(old_dir)},
                clear=False,
            ):
                self.assertEqual(get_app_data_dir(), new_dir.resolve())
            with mock.patch.dict(
                os.environ,
                {"VILLADION_DATA_DIR": "", "FISCH_MACRO_DATA_DIR": str(old_dir)},
                clear=False,
            ):
                self.assertEqual(get_app_data_dir(), old_dir.resolve())


# ---------------------------------------------------------------------- statistics
class StatsTests(unittest.TestCase):
    def test_record_snapshot_reload_reset(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "stats.json"
            store = StatsStore(path)
            store.record_cycle("m1", "Macro One")
            store.record_cycle("m1", "Macro One")
            store.record_cycle("m2", "Macro Two")
            store.record_session("m1", "Macro One", 2, 12.5, "Completed.", "2026-01-01T10:00:00+00:00", "2026-01-01T10:00:12+00:00")
            snap = store.snapshot(14)
            self.assertEqual(snap["total_cycles"], 3)
            self.assertEqual(snap["today"]["cycles"], 3)
            self.assertEqual(snap["total_sessions"], 1)
            self.assertAlmostEqual(snap["total_runtime_seconds"], 12.5)
            self.assertEqual(len(snap["daily_series"]), 14)
            self.assertEqual(snap["daily_series"][-1]["cycles"], 3)
            self.assertEqual(snap["macro_rows"][0]["name"], "Macro One")
            self.assertEqual(snap["macro_rows"][0]["cycles"], 2)
            self.assertAlmostEqual(snap["macro_rows"][0]["runtime_seconds"], 12.5)
            self.assertEqual(snap["recent_sessions"][0]["status"], "Completed.")
            self.assertEqual(snap["recent_sessions"][0]["cycles"], 2)

            reloaded = StatsStore(path)
            self.assertEqual(reloaded.total_cycles, 3)
            reloaded.reset()
            self.assertEqual(reloaded.total_cycles, 0)
            self.assertEqual(reloaded.snapshot()["recent_sessions"], [])

    def test_corrupt_stats_file_is_quarantined(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "stats.json"
            path.write_text("not json", encoding="utf-8")
            store = StatsStore(path)
            self.assertEqual(store.total_cycles, 0)
            self.assertEqual(len(list(Path(tmp).glob("stats.corrupt_*.json"))), 1)


# ---------------------------------------------------------------------- image detection
class DetectorTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        rng = np.random.default_rng(7)
        self.screen = rng.integers(0, 80, size=(140, 200, 3), dtype=np.uint8)
        self.screen[46:76, 92:142] = (240, 235, 225)
        self.screen[46:52, 92:142] = (20, 200, 220)
        self.template = self.screen[44:78, 90:144].copy()
        self.screen[44:78, 90:144] = self.template  # exact crop
        self.detector = ImageDetector(self.root / "templates", screenshot_func=lambda: self.screen.copy())
        self.image_path = self.root / "bite.png"
        self.image_path.write_bytes(self._encode(self.template))

    @staticmethod
    def _encode(rgb: np.ndarray) -> bytes:
        import cv2

        ok, encoded = cv2.imencode(".png", cv2.cvtColor(rgb, cv2.COLOR_RGB2BGR))
        assert ok
        return encoded.tobytes()

    def tearDown(self) -> None:
        self.tmp.cleanup()

    def test_find_existing_and_missing(self) -> None:
        name = self.detector.import_template(self.image_path)
        self.assertEqual(name, "bite.png")
        self.assertEqual(self.detector.list_templates(), ["bite.png"])
        match = self.detector.find(name, 0.9)
        self.assertTrue(match.found)
        self.assertEqual((match.x, match.y), (90, 44))
        self.assertGreaterEqual(match.confidence, 0.99)
        self.assertEqual(match.center, (90 + 27, 44 + 17))
        self.assertEqual(self.detector.template_size(name), (54, 34))

        # A screen without the element: use a fresh random pattern.
        other = np.random.default_rng(99).integers(0, 80, size=(140, 200, 3), dtype=np.uint8)
        not_found = self.detector.find(name, 0.9, screen_rgb=other)
        self.assertFalse(not_found.found)
        self.assertLess(not_found.confidence, 0.9)

        # Template larger than the screen must not crash.
        tiny = np.zeros((10, 10, 3), dtype=np.uint8)
        too_small = self.detector.find(name, 0.5, screen_rgb=tiny)
        self.assertFalse(too_small.found)

    def test_missing_template_and_unsafe_names(self) -> None:
        with self.assertRaises(ImageDetectionError):
            self.detector.find("nope.png", 0.8)
        with self.assertRaises(ImageDetectionError):
            self.detector.resolve_template("../bite.png")
        with self.assertRaises(ImageDetectionError):
            self.detector.resolve_template("sub/bite.png")

    def test_import_rules(self) -> None:
        self.assertEqual(self.detector.import_template(self.image_path), "bite.png")
        with self.assertRaises(FileExistsError):
            self.detector.import_template(self.image_path)
        self.assertEqual(self.detector.import_template(self.image_path, overwrite=True), "bite.png")
        escaped = self.detector.import_template(self.image_path, name="../../evil.png")
        self.assertEqual(escaped, "evil.png")
        self.assertTrue((self.root / "templates" / "evil.png").exists())
        self.assertFalse((self.root / "evil.png").exists())
        bad = self.root / "bad.png"
        bad.write_bytes(b"not an image")
        with self.assertRaises(ImageDetectionError):
            self.detector.import_template(bad)
        self.detector.remove_template("evil.png")
        self.assertNotIn("evil.png", self.detector.list_templates())


# ---------------------------------------------------------------------- engine
class EngineTests(unittest.TestCase):
    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.stats = StatsStore(Path(self.tmp.name) / "stats.json")
        self.backend = RecordingBackend()
        self.collector = Collector()
        self.detector = FakeDetector([Match(False, 0.2, template="x.png")])
        self.focus = FakeFocusGuard(True)
        self.settings = quick_settings()
        self.engine = self._make_engine()

    def tearDown(self) -> None:
        self.engine.shutdown(2.0)
        self.tmp.cleanup()

    def _make_engine(self, **kwargs) -> MacroEngine:
        return MacroEngine(
            backend=kwargs.get("backend", self.backend),
            detector=kwargs.get("detector", self.detector),
            stats=kwargs.get("stats", self.stats),
            listener=self.collector,
            settings_provider=lambda: self.settings,
            focus_guard=self.focus,
            rng=random.Random(1234),
        )

    def test_finite_fishing_workflow(self) -> None:
        macro = make_macro(
            [
                {"type": "key", "params": {"key": "1", "mode": "tap"}},
                {"type": "wait", "params": {"min_seconds": 0.01, "max_seconds": 0.02}},
                {"type": "key", "params": {"key": "1", "mode": "hold", "duration_min": 0.01, "duration_max": 0.02}},
                {"type": "wait", "params": {"min_seconds": 0.01, "max_seconds": 0.01}},
            ],
            repeat_count=2,
            name="Short Fishing",
        )
        result = run_engine(self.engine, self.collector, macro)
        self.assertEqual(result.status, "Completed.")
        self.assertEqual(result.cycles, 2)
        self.assertEqual(self.engine.cycle_count, 2)
        kinds = [(event[0], event[1]) for event in self.backend.events]
        self.assertEqual(
            kinds,
            [("press", "1"), ("down", "1"), ("up", "1"), ("press", "1"), ("down", "1"), ("up", "1")],
        )
        self.assertEqual(len(self.collector.cycles), 2)
        self.assertEqual(self.collector.cycles[-1]["cycle"], 2)
        self.assertEqual(self.collector.states, ["starting", "running", "stopped"])
        self.assertEqual(self.stats.total_cycles, 2)
        snapshot = self.stats.snapshot()
        self.assertEqual(snapshot["recent_sessions"][0]["cycles"], 2)
        self.assertEqual(snapshot["recent_sessions"][0]["status"], "Completed.")

    def test_repeat_action_and_click_and_stop(self) -> None:
        macro = make_macro(
            [
                {"type": "repeat", "params": {"count": 3}},
                {"type": "key", "params": {"key": "a"}},
                {"type": "repeat", "params": {"count": 2}},
                {"type": "mouse_click", "params": {"button": "right", "clicks": 2}},
                {"type": "stop", "params": {}},
                {"type": "key", "params": {"key": "z"}},
            ]
        )
        result = run_engine(self.engine, self.collector, macro)
        self.assertEqual(result.status, "Stopped by Stop action.")
        self.assertEqual(result.cycles, 0)  # a cycle counts only when the pass completes
        kinds = [(event[0], event[1]) for event in self.backend.events]
        self.assertEqual(kinds, [("press", "a")] * 3 + [("click", "right")] * 2)
        self.assertNotIn(("press", "z"), kinds)

    def test_image_condition_found_and_click(self) -> None:
        self.detector = FakeDetector([Match(False, 0.3), Match(True, 0.93, 10, 20, 30, 40, "bite.png")])
        self.engine = self._make_engine(detector=self.detector)
        macro = make_macro(
            [
                {"type": "image_condition", "params": {"template": "bite.png", "threshold": 0.8, "timeout_seconds": 1.0, "on_found": "click", "on_not_found": "stop"}},
                {"type": "key", "params": {"key": "e"}},
            ]
        )
        result = run_engine(self.engine, self.collector, macro)
        self.assertEqual(result.status, "Completed.")
        self.assertEqual(len(self.detector.calls), 2)
        self.assertEqual([(e[0], e[1]) for e in self.backend.events], [("click", "left"), ("press", "e")])

    def test_image_condition_missing_skip_next(self) -> None:
        macro = make_macro(
            [
                {"type": "image_condition", "params": {"template": "bite.png", "timeout_seconds": 0.0, "on_found": "continue", "on_not_found": "skip_next"}},
                {"type": "key", "params": {"key": "x"}},
                {"type": "key", "params": {"key": "y"}},
            ]
        )
        result = run_engine(self.engine, self.collector, macro)
        self.assertEqual(result.status, "Completed.")
        self.assertEqual([(e[0], e[1]) for e in self.backend.events], [("press", "y")])

    def test_image_condition_missing_stops(self) -> None:
        macro = make_macro(
            [
                {"type": "image_condition", "params": {"template": "bite.png", "timeout_seconds": 0.08, "on_not_found": "stop"}},
                {"type": "key", "params": {"key": "x"}},
            ]
        )
        result = run_engine(self.engine, self.collector, macro)
        self.assertEqual(result.status, "Stopped: image condition not met.")
        self.assertEqual(self.backend.events, [])
        self.assertGreaterEqual(len(self.detector.calls), 2)  # t=0 plus at least one poll

    def test_pause_freezes_delay_and_resume_continues(self) -> None:
        macro = make_macro(
            [
                {"type": "wait", "params": {"min_seconds": 0.25, "max_seconds": 0.25}},
                {"type": "key", "params": {"key": "a"}},
            ]
        )
        ok, message = self.engine.start(macro)
        self.assertTrue(ok, message)
        self.assertTrue(wait_until(lambda: self.engine.state == EngineState.RUNNING))
        time.sleep(0.05)
        self.assertTrue(self.engine.pause())
        self.assertEqual(self.engine.state, EngineState.PAUSED)
        time.sleep(0.2)
        self.assertEqual(self.backend.events, [])
        self.assertFalse(self.engine.start(macro)[0])
        self.assertTrue(self.engine.resume())
        self.assertTrue(self.collector.done.wait(3.0))
        self.assertEqual(self.collector.result.status, "Completed.")
        self.assertEqual([(e[0], e[1]) for e in self.backend.events], [("press", "a")])

    def test_emergency_stop_releases_held_key(self) -> None:
        macro = make_macro(
            [
                {"type": "key", "params": {"key": "a", "mode": "hold", "duration_min": 5.0, "duration_max": 5.0}},
                {"type": "key", "params": {"key": "b"}},
            ]
        )
        ok, message = self.engine.start(macro)
        self.assertTrue(ok, message)
        self.assertTrue(wait_until(lambda: ("down", "a") in [(e[0], e[1]) for e in self.backend.events]))
        started = time.monotonic()
        self.assertTrue(self.engine.emergency_stop())
        self.assertTrue(self.collector.done.wait(2.0))
        self.assertLess(time.monotonic() - started, 1.0)
        self.assertEqual(self.collector.result.status, "Emergency stop activated.")
        kinds = [(e[0], e[1]) for e in self.backend.events]
        self.assertEqual(kinds, [("down", "a"), ("up", "a")])
        self.assertEqual(self.engine.state, EngineState.STOPPED)
        self.assertEqual(self.collector.states[-2:], ["running", "stopped"])

    def test_stop_during_start_countdown(self) -> None:
        self.settings["safety"]["start_countdown_seconds"] = 5
        macro = make_macro([{"type": "key", "params": {"key": "a"}}])
        ok, _ = self.engine.start(macro)
        self.assertTrue(ok)
        self.assertEqual(self.engine.state, EngineState.STARTING)
        self.assertFalse(self.engine.pause())
        self.assertTrue(self.engine.stop("Stopped during countdown."))
        self.assertTrue(self.collector.done.wait(2.0))
        self.assertEqual(self.collector.result.status, "Stopped during countdown.")
        self.assertEqual(self.collector.result.cycles, 0)
        self.assertEqual(self.backend.events, [])

    def test_focus_guard_pauses_until_resume(self) -> None:
        self.settings["safety"]["pause_on_focus_loss"] = True
        self.settings["safety"]["target_window_title"] = "Roblox"
        self.focus.active = False
        macro = make_macro([{"type": "key", "params": {"key": "a"}}])
        ok, _ = self.engine.start(macro)
        self.assertTrue(ok)
        self.assertTrue(wait_until(lambda: self.engine.state == EngineState.PAUSED, 3.0))
        self.assertEqual(self.backend.events, [])
        self.assertTrue(any("not in focus" in message for message, _ in self.collector.statuses))
        self.focus.active = True
        self.assertTrue(self.engine.resume())
        self.assertTrue(self.collector.done.wait(3.0))
        self.assertEqual(self.collector.result.status, "Completed.")
        self.assertEqual([(e[0], e[1]) for e in self.backend.events], [("press", "a")])

    def test_input_rate_limit(self) -> None:
        self.settings["automation"]["min_input_interval_ms"] = 80
        self.engine = self._make_engine()
        macro = make_macro(
            [
                {"type": "key", "params": {"key": "a"}},
                {"type": "key", "params": {"key": "b"}},
                {"type": "mouse_click", "params": {"button": "left", "clicks": 1}},
            ]
        )
        result = run_engine(self.engine, self.collector, macro)
        self.assertEqual(result.status, "Completed.")
        times = [event[-1] for event in self.backend.events]
        self.assertEqual(len(times), 3)
        self.assertGreaterEqual(times[1] - times[0], 0.065)
        self.assertGreaterEqual(times[2] - times[1], 0.065)

    def test_cycle_rate_limit(self) -> None:
        self.settings["automation"]["max_cycles_per_minute"] = 600  # one cycle per 0.1 s
        self.engine = self._make_engine()
        macro = make_macro([{"type": "mouse_click", "params": {"button": "left", "clicks": 1}}], repeat_count=3)
        result = run_engine(self.engine, self.collector, macro)
        self.assertEqual(result.cycles, 3)
        times = [event[-1] for event in self.backend.events]
        self.assertGreaterEqual(times[1] - times[0], 0.085)
        self.assertGreaterEqual(times[2] - times[1], 0.085)

    def test_backend_error_is_reported(self) -> None:
        self.backend = FailingBackend()
        self.engine = self._make_engine(backend=self.backend)
        macro = make_macro([{"type": "key", "params": {"key": "a"}}])
        result = run_engine(self.engine, self.collector, macro)
        self.assertTrue(result.status.startswith("Error: simulated input failure"))
        self.assertEqual(result.cycles, 0)
        self.assertEqual(self.collector.states[-1], "stopped")
        self.assertEqual(self.stats.snapshot()["recent_sessions"][0]["status"], result.status)

    def test_hotkey_style_stop_between_cycles(self) -> None:
        self.settings["automation"]["min_input_interval_ms"] = 0
        macro = make_macro([{"type": "key", "params": {"key": "a"}}], repeat_count=0)
        ok, _ = self.engine.start(macro)
        self.assertTrue(ok)
        self.assertTrue(wait_until(lambda: self.engine.cycle_count >= 2))
        self.assertTrue(self.engine.stop("Stopped by user."))
        self.assertTrue(self.collector.done.wait(2.0))
        self.assertEqual(self.collector.result.status, "Stopped by user.")
        self.assertGreaterEqual(self.engine.cycle_count, 2)

    def test_unsupported_focus_guard_is_safe(self) -> None:
        self.focus.available = False
        self.settings["safety"]["pause_on_focus_loss"] = True
        self.settings["safety"]["target_window_title"] = "Roblox"
        macro = make_macro([{"type": "key", "params": {"key": "a"}}])
        result = run_engine(self.engine, self.collector, macro)
        self.assertEqual(result.status, "Completed.")
        self.assertTrue(any("not available" in message for message, _ in self.collector.statuses))


if __name__ == "__main__":
    unittest.main()
