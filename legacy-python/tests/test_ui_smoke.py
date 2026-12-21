"""Headless UI smoke tests for VILLADION.

The tests use Qt's ``offscreen`` platform when no display is available. They
exercise real pages, engine control, statistics, settings, the macro editor and
one live OpenCV image test with a synthetic screenshot.

Run from the project folder::

    python -m unittest tests.test_ui_smoke -v
"""

from __future__ import annotations

import copy
import os
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

import numpy as np
from PySide6.QtWidgets import QApplication, QLabel, QMessageBox, QPushButton

from automation.backend import RecordingBackend
from config.manager import ConfigManager
from image_detection.detector import ImageDetector
from ui.dialogs import ActionDialog
from ui.main_window import MainWindow
from ui.pages.dashboard_page import DashboardPage
from ui.theme import active_theme_name, apply_theme
from utils.hotkeys import GlobalHotkeyManager

PAGES = ["Dashboard", "Fishing Macro", "Macro Editor", "Image Recognition", "Statistics", "Settings"]


def _encode_png(rgb: np.ndarray) -> bytes:
    import cv2

    ok, encoded = cv2.imencode(".png", cv2.cvtColor(rgb, cv2.COLOR_RGB2BGR))
    assert ok
    return encoded.tobytes()


class MainWindowSmokeTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.app = QApplication.instance() or QApplication([])
        cls.app.setStyle("Fusion")

    def setUp(self) -> None:
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)

        cfg = ConfigManager(self.root / "data")
        settings = copy.deepcopy(cfg.settings)
        settings["safety"]["start_countdown_seconds"] = 0
        settings["safety"]["pause_on_focus_loss"] = False
        settings["automation"]["min_input_interval_ms"] = 0
        settings["automation"]["max_cycles_per_minute"] = 0
        settings["automation"]["detection_poll_interval_ms"] = 50
        settings["ui"]["page_transitions"] = False
        settings["logging"]["file_logging"] = False
        settings["logging"]["verbose_actions"] = True
        settings["startup"]["backup_on_launch"] = False
        settings["startup"]["backup_on_exit"] = False
        settings["startup"]["keep_last_page"] = False
        settings["image_detection"]["test_poll_interval_ms"] = 50
        cfg.save_settings(settings)
        self.cfg = cfg
        apply_theme(self.app, cfg.settings["theme"])

        # Global hotkeys need a desktop session. Replace only their registration.
        self.hotkey_patch = mock.patch.object(
            GlobalHotkeyManager, "start", return_value=(False, "Global hotkeys disabled for this UI test.")
        )
        self.hotkey_patch.start()
        self.addCleanup(self.hotkey_patch.stop)

        self.win = MainWindow(cfg)
        self.addCleanup(self._cleanup_window)
        self.win.resize(1340, 850)
        self.win.show()
        self._pump(0.05)

        self.backend = RecordingBackend()
        self.win.controller.backend = self.backend
        self.win.controller.engine._backend = self.backend

        # Synthetic screen with a unique element and a matching template.
        rng = np.random.default_rng(11)
        self.screen = rng.integers(0, 80, size=(180, 280, 3), dtype=np.uint8)
        self.screen[70:100, 150:200] = (240, 236, 226)
        self.screen[70:76, 150:200] = (20, 200, 220)
        template = self.screen[68:102, 148:202].copy()
        self.screen[68:102, 148:202] = template
        template_file = self.root / "bite.png"
        template_file.write_bytes(_encode_png(template))
        self.detector = ImageDetector(cfg.templates_dir, screenshot_func=lambda: self.screen.copy())
        self.template_name = self.detector.import_template(template_file)
        self.win.controller.detector = self.detector
        self.win.controller.engine._detector = self.detector

    def _cleanup_window(self) -> None:
        try:
            if self.win.controller.is_active:
                self.win.controller.engine.stop("Stopped by test cleanup.")
                self.win.controller.shutdown(1.5)
            self.win.editor_page._dirty = False
            self._pump(0.02)
            self.win.close()
            self._pump(0.05)
        except Exception:
            pass

    # ------------------------------------------------------------------ helpers
    def _pump(self, seconds: float) -> None:
        deadline = time.monotonic() + seconds
        while time.monotonic() < deadline:
            self.app.processEvents()
            time.sleep(0.01)
        self.app.processEvents()

    def _pump_until(self, predicate, timeout: float = 5.0) -> bool:
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            self.app.processEvents()
            if predicate():
                self._pump(0.04)
                return True
            time.sleep(0.01)
        self.app.processEvents()
        return bool(predicate())

    def _set_fishing_form(self, repeat: int, cast: float = 0.01, reel: float = 0.01, cycle: float = 0.01) -> None:
        page = self.win.fishing_page
        page.cast_key.setText("q")
        page.reel_key.setText("e")
        page.cast_min.setValue(cast)
        page.cast_max.setValue(cast)
        page.reel_min.setValue(reel)
        page.reel_max.setValue(reel)
        page.cycle_min.setValue(cycle)
        page.cycle_max.setValue(cycle)
        page.repeat_spin.setValue(repeat)

    # ------------------------------------------------------------------ tests
    def test_01_navigation_and_live_values(self) -> None:
        self.assertEqual(self.win.page_title.text(), "Dashboard")
        for index, name in enumerate(PAGES):
            self.win.navigate(name, animate=False)
            self._pump(0.03)
            self.assertEqual(self.win.stack.currentIndex(), index)
            self.assertEqual(self.win.page_title.text(), name)
            self.assertTrue(self.win.nav_buttons[name].isChecked())
            self.assertTrue(self.win.page_widgets[name].isVisible(), name)
            self.assertFalse(self.win.nav_buttons[PAGES[(index + 1) % len(PAGES)]].isChecked())
            self.assertEqual(self.cfg.settings["ui"]["last_page"], name)
        self.win.navigate("Dashboard", animate=False)
        self._pump(0.06)
        page: DashboardPage = self.win.dashboard
        self.assertNotEqual(page.cpu_value.text(), "—")
        self.assertNotEqual(page.mem_value.text(), "—")
        self.assertIn("MB", page.mem_note.text())
        self.assertEqual(page.card_status.value_label.text(), "Stopped")
        self.assertEqual(self.win.status_pill.property("state"), "stopped")
        self.assertFalse(self.win.sidebar_stop_btn.isEnabled())

    def test_02_fishing_run_pause_emergency_stop_and_stats(self) -> None:
        page = self.win.fishing_page
        self.win.navigate("Fishing Macro", animate=False)
        self._pump(0.03)
        self._set_fishing_form(repeat=1)
        page.btn_start.click()
        self.assertTrue(
            self._pump_until(lambda: self.win.controller.stats.total_sessions == 1 and self.win.controller.state.value == "stopped", 5.0),
            "the one-cycle fishing run did not finish",
        )
        events = [(event[0], event[1]) for event in self.backend.events]
        self.assertEqual(events, [("press", "q"), ("down", "e"), ("up", "e")])
        self.assertEqual(self.cfg.settings["fishing"]["cast_key"], "q")
        snapshot = self.cfg.stats_path
        self.assertTrue(snapshot.exists())
        self.assertEqual(self.win.controller.stats.total_cycles, 1)
        self.assertEqual(self.win.controller.stats.snapshot()["recent_sessions"][0]["cycles"], 1)
        self.assertIn("Completed", self.win.controller.stats.snapshot()["recent_sessions"][0]["status"])
        self.assertEqual(page.status_pill.property("state"), "stopped")
        self.assertTrue(page.btn_start.isEnabled())
        self.assertFalse(page.btn_pause.isEnabled())
        self.assertEqual(self.win.dashboard.card_cycles.value_label.text(), "1")
        self.assertTrue(self.win.log_entries)
        self.assertTrue(any("Run finished" in message for _, _, message in self.win.log_entries))
        self.assertTrue(any("Tap key [q]" in message for _, level, message in self.win.log_entries if level == "action"))

        # Now run unlimited, pause, check that input stops, then resume and emergency stop.
        self.backend.events.clear()
        self._set_fishing_form(repeat=0, cast=0.08, reel=0.05, cycle=0.05)
        page.btn_start.click()
        self.assertTrue(self._pump_until(lambda: self.win.controller.state.value == "running" and len(self.backend.events) >= 3, 4.0))
        self.win.pause_resume()
        self.assertTrue(self._pump_until(lambda: self.win.controller.state.value == "paused", 2.0))
        self.assertEqual(page.status_pill.property("state"), "paused")
        self.assertEqual(page.btn_pause.text(), "Resume")
        self.assertEqual(self.win.controller.engine.last_status, "Paused by user.")
        self.assertEqual(page.last_event_label.text(), "Paused by user.")
        self.win.dashboard._refresh_live()
        self.assertEqual(self.win.dashboard.card_status.sub_label.text(), "Paused by user.")
        paused_count = len(self.backend.events)
        self._pump(0.25)
        self.assertEqual(len(self.backend.events), paused_count, "input was sent while paused")
        self.win.pause_resume()
        self.assertTrue(self._pump_until(lambda: self.win.controller.state.value == "running", 2.0))
        cycles_before = self.win.controller.engine.cycle_count
        self.assertTrue(
            self._pump_until(
                lambda: len(self.backend.events) > paused_count and self.win.controller.engine.cycle_count > cycles_before,
                5.0,
            )
        )
        self.win.emergency_stop()
        self.assertTrue(
            self._pump_until(
                lambda: self.win.controller.state.value == "stopped" and self.win.controller.stats.total_sessions == 2,
                3.0,
            ),
            "emergency stop did not finish the run",
        )
        events = [(event[0], event[1]) for event in self.backend.events]
        downs = sum(1 for kind, key in events if kind == "down" and key == "e")
        ups = sum(1 for kind, key in events if kind == "up" and key == "e")
        self.assertEqual(downs, ups, "a held key was not released after emergency stop")
        statuses = self.win.controller.stats.snapshot()["recent_sessions"]
        self.assertIn("Emergency stop", statuses[0]["status"])
        self.assertTrue(any("EMERGENCY STOP" in message for _, _, message in self.win.log_entries))
        self.assertEqual(page.status_pill.property("state"), "stopped")
        self.assertFalse(self.win.sidebar_stop_btn.isEnabled())

        # Statistics page shows the recorded session and the cycle.
        self.win.navigate("Statistics", animate=False)
        self._pump(0.05)
        stats_page = self.win.stats_page
        self.assertEqual(stats_page.sessions_table.rowCount(), 2)
        self.assertEqual(stats_page.macro_table.rowCount(), 1)
        self.assertNotEqual(stats_page.card_total.value_label.text(), "0")

        # Log view clears without touching the statistics.
        self.win.navigate("Dashboard", animate=False)
        self._pump(0.05)
        self.win.clear_log_view()
        self.assertEqual(len(self.win.log_entries), 0)
        self.assertIn("empty", self.win.dashboard.log_view.toPlainText().lower())
        self.assertEqual(self.win.controller.stats.total_sessions, 2)

    def test_03_settings_save_theme_and_backup(self) -> None:
        self.win.navigate("Settings", animate=False)
        self._pump(0.05)
        page = self.win.settings_page
        self.assertIn("disabled for this UI test", page.hotkey_status.text())
        self.assertEqual(page.theme_combo.currentData(), "navy")
        self.assertEqual(page.data_path_label.text(), str(self.cfg.data_dir))

        page.theme_combo.setCurrentIndex(page.theme_combo.findData("midnight"))
        page.countdown.setValue(4)
        page.min_interval.setValue(200)
        page.log_file_toggle.setChecked(False)
        self.assertIn("Unsaved changes", page.dirty_label.text())
        page.btn_save.click()
        self._pump(0.08)
        self.assertEqual(self.cfg.settings["theme"], "midnight")
        self.assertEqual(active_theme_name(), "midnight")
        self.assertEqual(self.cfg.settings["safety"]["start_countdown_seconds"], 4)
        self.assertEqual(self.cfg.settings["automation"]["min_input_interval_ms"], 200)
        self.assertIn("#0e0d2a", self.app.styleSheet())
        self.assertIn("4 s", self.win.fishing_page.countdown_hint.text())
        self.assertEqual(page.dirty_label.text(), "Settings saved.")
        self.assertTrue(page.backup_status.text().startswith("Settings saved"))
        # Saving must persist to disk.
        self.assertEqual(ConfigManager(self.cfg.data_dir).settings["theme"], "midnight")

        page.theme_combo.setCurrentIndex(page.theme_combo.findData("graphite"))
        self.assertIn("Unsaved changes", page.dirty_label.text())
        page.btn_revert.click()
        self._pump(0.03)
        self.assertEqual(page.theme_combo.currentData(), "midnight")
        self.assertEqual(active_theme_name(), "midnight")
        self.assertEqual(page.countdown.value(), 4)

        page.btn_backup.click()
        self._pump(0.05)
        self.assertIn("Backup created:", page.backup_status.text())
        backups = self.cfg.list_backups()
        self.assertTrue(backups)
        self.assertTrue(backups[0].name.startswith("villadion_manual_"))

        # New fishing settings must be reused by Start (shown through the blueprint/collect path).
        self.win.navigate("Fishing Macro", animate=False)
        self._pump(0.03)
        self.assertEqual(self.win.fishing_page.collect_config()["cast_key"], "1")

    def test_04_editor_new_save_duplicate(self) -> None:
        self.win.navigate("Macro Editor", animate=False)
        self._pump(0.05)
        page = self.win.editor_page
        before = len(self.cfg.macros.list_macros())
        self.assertGreaterEqual(before, 2)
        page.btn_new.click()
        self._pump(0.03)
        self.assertEqual(page.heading.text(), "New macro")
        page.name_edit.setText("Smoke Macro")
        page.repeat_spin.setValue(2)
        page._actions = [
            {"type": "key", "params": {"key": "a", "mode": "tap"}},
            {"type": "wait", "params": {"min_seconds": 0.01, "max_seconds": 0.02}},
        ]
        page._refresh_actions(select_row=0)
        page._mark_dirty()
        self.assertTrue(page.has_unsaved_changes())
        page.btn_save.click()
        self._pump(0.05)
        self.assertFalse(page.has_unsaved_changes())
        self.assertEqual(page.heading.text(), "Smoke Macro")
        macros = self.cfg.macros.list_macros()
        self.assertEqual(len(macros), before + 1)
        saved = next(m for m in macros if m.name == "Smoke Macro")
        self.assertEqual(saved.repeat_count, 2)
        self.assertEqual([a["type"] for a in saved.actions], ["key", "wait"])
        self.assertEqual(page.status_label.text().split(" at ")[0], "Saved")

        page.btn_duplicate.click()
        self._pump(0.05)
        self.assertEqual(page.heading.text(), "Smoke Macro (copy)")
        self.assertEqual(len(self.cfg.macros.list_macros()), before + 2)
        self.assertFalse(page.has_unsaved_changes())

        # Revert returns to the saved content after an edit.
        page.name_edit.setText("Changed Name")
        self.assertTrue(page.has_unsaved_changes())
        page.btn_revert.click()
        self._pump(0.03)
        self.assertEqual(page.name_edit.text(), "Smoke Macro (copy)")
        self.assertFalse(page.has_unsaved_changes())

    def test_05_action_dialog_validation(self) -> None:
        warnings: list[str] = []

        def fake_warning(parent, title, text, *args, **kwargs):
            warnings.append(str(text))
            return QMessageBox.StandardButton.Ok

        with mock.patch.object(QMessageBox, "warning", side_effect=fake_warning):
            dialog = ActionDialog(
                None,
                action=None,
                templates_provider=lambda: ["bite.png"],
                import_callback=None,
                defaults=self.cfg.settings,
                is_last=True,
            )
            # Empty key name is rejected.
            dialog.key_edit.setText("")
            dialog._on_accept()
            self.assertIsNone(dialog.result_action())
            self.assertTrue(warnings)
            # A valid tap key is accepted.
            dialog.key_edit.setText("space")
            dialog._on_accept()
            action = dialog.result_action()
            self.assertEqual(action, {"type": "key", "params": {"key": "space", "mode": "tap"}})

            # Repeat as the last action is rejected.
            dialog.type_combo.setCurrentIndex(dialog.type_combo.findData("repeat"))
            dialog.repeat_count.setValue(3)
            dialog._on_accept()
            self.assertIsNone(dialog.result_action())
            dialog.deleteLater()

            # Image condition with defaults.
            dialog = ActionDialog(None, action=None, templates_provider=lambda: ["bite.png"], defaults=self.cfg.settings, is_last=False)
            dialog.type_combo.setCurrentIndex(dialog.type_combo.findData("image_condition"))
            dialog.template_combo.setCurrentIndex(0)
            dialog.threshold_spin.setValue(0.9)
            dialog.timeout_spin.setValue(2.5)
            dialog.found_combo.setCurrentIndex(dialog.found_combo.findData("click"))
            dialog.missing_combo.setCurrentIndex(dialog.missing_combo.findData("skip_next"))
            dialog._on_accept()
            action = dialog.result_action()
            self.assertIsNotNone(action)
            self.assertEqual(action["type"], "image_condition")
            self.assertEqual(action["params"]["template"], "bite.png")
            self.assertAlmostEqual(action["params"]["threshold"], 0.9)
            self.assertEqual(action["params"]["on_found"], "click")
            self.assertEqual(action["params"]["on_not_found"], "skip_next")

            # A hold key keeps its duration range.
            dialog = ActionDialog(None, action=None, defaults=self.cfg.settings, is_last=True)
            dialog.key_edit.setText("e")
            dialog.key_mode_combo.setCurrentIndex(dialog.key_mode_combo.findData("hold"))
            dialog.hold_min.setValue(0.4)
            dialog.hold_max.setValue(0.9)
            dialog._on_accept()
            action = dialog.result_action()
            self.assertEqual(action["params"]["mode"], "hold")
            self.assertEqual((action["params"]["duration_min"], action["params"]["duration_max"]), (0.4, 0.9))

    def test_06_image_live_test_found_and_cancel(self) -> None:
        self.win.navigate("Image Recognition", animate=False)
        self._pump(0.06)
        page = self.win.image_page
        self.assertEqual(page.template_list.count(), 1)
        self.assertEqual(page.template_list.currentItem().text(), "bite.png")
        self.assertFalse(page.template_preview.pixmap().isNull())
        self.assertIn("54 × 34 px", page.template_meta.text())
        page.test_combo.setCurrentIndex(page.test_combo.findData("bite.png"))
        page.timeout_spin.setValue(1.0)
        page.poll_spin.setValue(50)
        page.preview_toggle.set_value(True)

        # Cancel during the 1 s warm-up delay.
        page.test_button.click()
        self._pump(0.05)
        self.assertFalse(page.test_button.isEnabled())
        page.cancel_button.click()
        self._pump(0.05)
        self.assertIn("cancelled", page.test_status.text().lower())
        self.assertTrue(page.test_button.isEnabled())

        # Full live test against the synthetic screenshot.
        page.test_button.click()
        found = self._pump_until(lambda: "Match found" in page.test_status.text(), 6.0)
        self.assertTrue(found, f"live image test did not find the template: {page.test_status.text()}")
        self.assertTrue(page.test_button.isEnabled())
        self.assertTrue(page._thread is None)
        self.assertFalse(page.test_preview.isHidden())
        self.assertFalse(page.test_preview.pixmap().isNull())
        self.assertEqual(page.test_status.objectName(), "statusOk")
        self.assertIn("100%", page.test_status.text())

        # Save detection defaults.
        page.threshold_slider.setValue(88)
        page.timeout_spin.setValue(2.5)
        page._on_save_settings()
        self._pump(0.03)
        self.assertAlmostEqual(self.cfg.settings["image_detection"]["threshold"], 0.88)
        self.assertAlmostEqual(self.cfg.settings["image_detection"]["timeout_seconds"], 2.5)
        self.assertIn("saved", page.save_status.text().lower())

    def test_07_branding_in_window(self) -> None:
        self.assertEqual(self.win.windowTitle(), "VILLADION")
        brand = self.win.findChild(QLabel, "brandTitle")
        self.assertIsNotNone(brand)
        self.assertEqual(brand.text(), "VILLADION")
        for page_name in PAGES:
            self.win.navigate(page_name, animate=False)
            self._pump(0.04)
            for widget in self.win.page_widgets[page_name].findChildren(QLabel) + self.win.page_widgets[page_name].findChildren(QPushButton):
                self.assertNotIn("fisch", widget.text().casefold(), f"old brand text on {page_name}: {widget.text()!r}")


if __name__ == "__main__":
    unittest.main()
