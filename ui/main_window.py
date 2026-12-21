"""Main window: sidebar navigation, header status and page coordination."""

from __future__ import annotations

import copy
import logging
from collections import deque
from datetime import datetime
from pathlib import Path
from typing import Any

from PySide6.QtCore import QEasingCurve, QObject, QPropertyAnimation, QUrl, Qt, Signal
from PySide6.QtGui import QDesktopServices
from PySide6.QtWidgets import (
    QApplication,
    QFrame,
    QGraphicsOpacityEffect,
    QHBoxLayout,
    QLabel,
    QMainWindow,
    QMessageBox,
    QScrollArea,
    QStackedWidget,
    QVBoxLayout,
    QWidget,
)

from analytics.stats import StatsStore
from automation.fishing import build_fishing_macro
from macro_engine.engine import EngineState, RunResult
from macro_engine.models import Macro
from ui.controller import EngineController
from ui.pages.dashboard_page import DashboardPage
from ui.pages.editor_page import EditorPage
from ui.pages.fishing_page import FishingPage
from ui.pages.image_page import ImagePage
from ui.pages.settings_page import SettingsPage
from ui.pages.stats_page import StatsPage
from ui.theme import apply_theme, colors
from ui.widgets import (
    NAV_ITEMS,
    GlassCard,
    LogoMark,
    MetricCard,
    NavButton,
    StatusPill,
    ToggleSwitch,
    caps_label,
    hint_label,
    make_button,
)
from utils.formatting import format_clock
from utils.hotkeys import GlobalHotkeyManager, display_hotkey
from utils.logging_setup import configure_logging
from utils.paths import APP_TITLE, APP_VERSION

log = logging.getLogger("villadion.ui")

_LEVEL_TO_LOGGING = {
    "debug": logging.DEBUG,
    "action": logging.INFO,
    "info": logging.INFO,
    "success": logging.INFO,
    "warning": logging.WARNING,
    "error": logging.ERROR,
}

_PAGE_NAMES = [name for _, name, _ in NAV_ITEMS]


class _HotkeySignals(QObject):
    emergencyStop = Signal()
    stopMacro = Signal()
    pauseResume = Signal()


class MainWindow(QMainWindow):
    """Top-level window. Owns the engine controller, hotkeys and pages."""

    def __init__(self, cfg: Any, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.cfg = cfg
        self.log_entries: deque[tuple[str, str, str]] = deque(maxlen=500)
        self._current_page = ""
        self._has_navigated = False
        self._transition_anim: QPropertyAnimation | None = None
        self._transition_page: QWidget | None = None
        self.hotkeys_available = False
        self.hotkey_error = ""

        self.stats = StatsStore(cfg.stats_path)
        self.controller = EngineController(cfg, self.stats, self)
        self.controller.stateChanged.connect(self._on_state_changed)
        self.controller.statusMessage.connect(self._on_status)
        self.controller.actionLogged.connect(self._on_action)
        self.controller.cycleCompleted.connect(self._on_cycle)
        self.controller.runFinished.connect(self._on_run_finished)

        self.hotkey_manager = GlobalHotkeyManager()
        self._hotkey_signals = _HotkeySignals(self)
        self._hotkey_signals.emergencyStop.connect(self.emergency_stop)
        self._hotkey_signals.stopMacro.connect(lambda: self.stop_macro("Stopped by global hotkey."))
        self._hotkey_signals.pauseResume.connect(self.pause_resume)

        self.setWindowTitle(APP_TITLE)
        self.resize(1340, 850)
        self.setMinimumSize(1100, 700)

        self._build_ui()
        self._register_hotkeys()
        self._update_hotkey_labels()

        start_page = "Dashboard"
        if self.cfg.settings["startup"].get("keep_last_page", True):
            candidate = self.cfg.settings["ui"].get("last_page", "Dashboard")
            if candidate in _PAGE_NAMES:
                start_page = candidate
        self.navigate(start_page, animate=False)
        self._apply_state(self.controller.state.value)

    # ================================================================== UI build
    def _build_ui(self) -> None:
        central = QWidget()
        central.setObjectName("root")
        self.setCentralWidget(central)
        root_layout = QHBoxLayout(central)
        root_layout.setContentsMargins(0, 0, 0, 0)
        root_layout.setSpacing(0)

        # ---------------------------------------------------------- sidebar
        sidebar = QWidget()
        sidebar.setObjectName("sidebar")
        sidebar.setFixedWidth(238)
        side = QVBoxLayout(sidebar)
        side.setContentsMargins(0, 22, 0, 16)
        side.setSpacing(0)

        brand = QHBoxLayout()
        brand.setContentsMargins(22, 0, 16, 0)
        brand.setSpacing(10)
        brand.addWidget(LogoMark())
        brand_text = QVBoxLayout()
        brand_text.setSpacing(0)
        brand_title = QLabel(APP_TITLE)
        brand_title.setObjectName("brandTitle")
        brand_sub = QLabel("AUTOMATION SUITE")
        brand_sub.setObjectName("brandSub")
        brand_text.addWidget(brand_title)
        brand_text.addWidget(brand_sub)
        brand.addLayout(brand_text)
        brand.addStretch(1)
        side.addLayout(brand)
        side.addSpacing(24)

        nav_layout = QVBoxLayout()
        nav_layout.setContentsMargins(0, 0, 0, 0)
        nav_layout.setSpacing(3)
        self.nav_buttons: dict[str, NavButton] = {}
        for number, name, _subtitle in NAV_ITEMS:
            button = NavButton(number, name)
            button.clicked.connect(lambda checked=False, page_name=name: self.navigate(page_name))
            self.nav_buttons[name] = button
            nav_layout.addWidget(button)
        side.addLayout(nav_layout)
        side.addStretch(1)

        safety_wrap = QHBoxLayout()
        safety_wrap.setContentsMargins(14, 0, 14, 8)
        safety_card = GlassCard(padding=14, radius=14)
        safety_card.body.setSpacing(6)
        top = QHBoxLayout()
        top.setContentsMargins(0, 0, 0, 0)
        top.addWidget(caps_label("Safety rail", "smallCaps"))
        top.addStretch(1)
        self.emergency_chip = QLabel("F8")
        self.emergency_chip.setObjectName("emergencyChip")
        top.addWidget(self.emergency_chip)
        safety_card.body.addLayout(top)
        safety_title = QLabel("Emergency stop")
        safety_title.setObjectName("h3")
        safety_card.body.addWidget(safety_title)
        safety_card.body.addWidget(hint_label("Stops the macro at once. Works from any application."))
        self.sidebar_stop_btn = make_button("Stop Everything", "dangerSolid", small=True)
        self.sidebar_stop_btn.clicked.connect(self.emergency_stop)
        safety_card.body.addWidget(self.sidebar_stop_btn)
        safety_wrap.addWidget(safety_card)
        side.addLayout(safety_wrap)

        version = QLabel(f"v{APP_VERSION}  ·  Local only")
        version.setObjectName("versionLabel")
        version.setAlignment(Qt.AlignmentFlag.AlignHCenter)
        version.setWordWrap(True)
        version.setContentsMargins(12, 4, 12, 0)
        side.addWidget(version)
        root_layout.addWidget(sidebar)

        # ---------------------------------------------------------- content
        content = QWidget()
        content_layout = QVBoxLayout(content)
        content_layout.setContentsMargins(26, 22, 22, 18)
        content_layout.setSpacing(16)

        header = QHBoxLayout()
        header.setSpacing(10)
        heading_col = QVBoxLayout()
        heading_col.setSpacing(1)
        self.page_title = QLabel("Dashboard")
        self.page_title.setObjectName("pageTitle")
        self.page_subtitle = QLabel("")
        self.page_subtitle.setObjectName("pageSubtitle")
        heading_col.addWidget(self.page_title)
        heading_col.addWidget(self.page_subtitle)
        header.addLayout(heading_col)
        header.addStretch(1)
        self.header_hotkeys = QLabel("")
        self.header_hotkeys.setObjectName("hintChip")
        header.addWidget(self.header_hotkeys, 0, Qt.AlignmentFlag.AlignVCenter)
        self.status_pill = StatusPill("stopped")
        header.addWidget(self.status_pill, 0, Qt.AlignmentFlag.AlignVCenter)
        content_layout.addLayout(header)

        self.stack = QStackedWidget()
        self.page_widgets: dict[str, QWidget] = {}
        self.dashboard = DashboardPage(self)
        self.fishing_page = FishingPage(self)
        self.editor_page = EditorPage(self)
        self.image_page = ImagePage(self)
        self.stats_page = StatsPage(self)
        self.settings_page = SettingsPage(self)
        page_objects: list[tuple[str, QWidget]] = [
            ("Dashboard", self.dashboard),
            ("Fishing Macro", self.fishing_page),
            ("Macro Editor", self.editor_page),
            ("Image Recognition", self.image_page),
            ("Statistics", self.stats_page),
            ("Settings", self.settings_page),
        ]
        for name, page in page_objects:
            page.setObjectName("scrollContent")
            scroll = QScrollArea()
            scroll.setWidgetResizable(True)
            scroll.setFrameShape(QFrame.Shape.NoFrame)
            scroll.setHorizontalScrollBarPolicy(Qt.ScrollBarPolicy.ScrollBarAlwaysOff)
            scroll.setWidget(page)
            self.stack.addWidget(scroll)
            self.page_widgets[name] = page
        content_layout.addWidget(self.stack, 1)
        root_layout.addWidget(content, 1)

    # ================================================================== navigation
    def navigate(self, name: str, *, animate: bool = True) -> None:
        if name not in _PAGE_NAMES:
            name = "Dashboard"
        index = _PAGE_NAMES.index(name)
        if not (index == self.stack.currentIndex() and name == self._current_page):
            self.stack.setCurrentIndex(index)
        for button_name, button in self.nav_buttons.items():
            button.setChecked(button_name == name)
        meta = next(item for item in NAV_ITEMS if item[1] == name)
        self.page_title.setText(name)
        self.page_subtitle.setText(meta[2])
        self._current_page = name
        self.cfg.settings["ui"]["last_page"] = name
        page = self.page_widgets[name]
        try:
            page.on_show()
        except Exception:
            log.exception("Page '%s' failed while refreshing", name)

        if self._transition_anim is not None:
            self._transition_anim.stop()
        if self._transition_page is not None and self._transition_page is not page:
            self._transition_page.setGraphicsEffect(None)
            self._transition_page = None
        self._transition_anim = None

        transitions_on = bool(self.cfg.settings["ui"].get("page_transitions", True))
        if animate and transitions_on and self.isVisible() and self._has_navigated:
            effect = QGraphicsOpacityEffect(page)
            effect.setOpacity(0.2)
            page.setGraphicsEffect(effect)
            animation = QPropertyAnimation(effect, b"opacity", self)
            animation.setDuration(170)
            animation.setStartValue(0.2)
            animation.setEndValue(1.0)
            animation.setEasingCurve(QEasingCurve.Type.OutCubic)
            animation.finished.connect(lambda p=page: self._finish_transition(p))
            self._transition_page = page
            self._transition_anim = animation
            animation.start()
        self._has_navigated = True

    def _finish_transition(self, page: QWidget) -> None:
        if self._transition_page is page:
            page.setGraphicsEffect(None)
            self._transition_page = None
            self._transition_anim = None

    # ================================================================== engine events
    def _apply_state(self, state: str) -> None:
        self.status_pill.set_state(state)
        self.sidebar_stop_btn.setEnabled(state != EngineState.STOPPED.value)
        for name, page in self.page_widgets.items():
            try:
                page.apply_engine_state(state)
            except Exception:
                log.exception("Page '%s' failed to apply engine state", name)

    def _on_state_changed(self, state_value: str) -> None:
        # Ignore queued signals that arrive after the engine has moved on.
        if self.controller.state.value != state_value:
            return
        self._apply_state(state_value)

    def _on_status(self, message: str, level: str) -> None:
        self.log_event(message, level, source="ENGINE")
        for page in self.page_widgets.values():
            try:
                page.apply_engine_status(message, level)
            except Exception:
                log.exception("A page failed to show an engine status")

    def _on_action(self, message: str) -> None:
        if self.cfg.settings.get("logging", {}).get("verbose_actions", True):
            self.log_event(message, "action", source="ENGINE")

    def _on_cycle(self, info: dict[str, Any]) -> None:
        limit = int(info.get("limit", 0))
        suffix = f" of {limit}" if limit else ""
        self.log_event(f"Cycle {info.get('cycle')}{suffix} complete.", "debug", source="CYCLE")
        for page in self.page_widgets.values():
            try:
                page.apply_cycle(info)
            except Exception:
                log.exception("A page failed to apply cycle info")

    def _on_run_finished(self, result: RunResult) -> None:
        self._apply_state(self.controller.state.value)
        status = result.status or ""
        lowered = status.lower()
        if lowered.startswith("error"):
            level = "error"
        elif lowered.startswith(("stopped", "emergency", "paused")):
            level = "warning"
        else:
            level = "success"
        self.log_event(
            f"Run finished — {result.macro_name}: {status} {result.cycles} cycle(s) in {format_clock(result.duration_seconds)}.",
            level,
            source="SESSION",
        )

    # ================================================================== controls
    def start_macro(self, macro: Macro) -> bool:
        state = self.controller.state
        if state != EngineState.STOPPED:
            QMessageBox.information(
                self,
                "Macro already active",
                "A macro is already running or paused. Stop it before you start another one.",
            )
            return False
        self.log_event(
            f"Start requested: '{macro.name}' ({'unlimited' if macro.repeat_count == 0 else str(macro.repeat_count) + ' cycle(s)'}).",
            "info",
            source="USER",
        )
        try:
            ok, message = self.controller.start(macro)
        except Exception as exc:
            ok, message = False, f"Could not start the macro: {exc}"
        if not ok:
            self.log_event(message, "error", source="ENGINE")
            QMessageBox.warning(self, "Could not start macro", message)
            return False
        return True

    def start_fishing_from_form(self) -> None:
        config = self.fishing_page.collect_config()
        if config is None:
            if self._current_page != "Fishing Macro":
                self.navigate("Fishing Macro")
            return
        if not self.fishing_page.save_config_to_settings(config, silent=True):
            QMessageBox.warning(
                self,
                "Could not start",
                "The fishing settings could not be saved to disk. Check the log for details.",
            )
            return
        if self.controller.state != EngineState.STOPPED:
            self.start_macro(build_fishing_macro(config))
            return
        try:
            macro = build_fishing_macro(config)
        except Exception as exc:
            self.log_event(f"Could not build the fishing macro: {exc}", "error", source="ENGINE")
            QMessageBox.warning(self, "Could not start macro", f"The fishing settings are not valid:\n{exc}")
            return
        self.start_macro(macro)

    def pause_resume(self) -> None:
        result = self.controller.toggle_pause()
        if result is None:
            if self.controller.state == EngineState.STARTING:
                self.log_event("Pause is not available during the start countdown. Use Stop or wait for Running.", "debug", source="USER")
            else:
                self.log_event("Pause / Resume ignored: no running macro.", "debug", source="USER")

    def stop_macro(self, reason: str = "Stopped by user.") -> None:
        if not self.controller.is_active:
            self.log_event("Stop ignored: no macro is running.", "debug", source="USER")
            return
        self.controller.stop(reason)

    def emergency_stop(self) -> None:
        if not self.controller.is_active:
            self.log_event("Emergency stop pressed, but no macro is running.", "info", source="SAFETY")
            return
        self.log_event("EMERGENCY STOP pressed. Stopping all automation now.", "warning", source="SAFETY")
        self.controller.emergency_stop()

    # ================================================================== logging
    def log_event(self, message: str, level: str = "info", *, source: str = "APP") -> None:
        level_key = level if level in _LEVEL_TO_LOGGING else "info"
        try:
            log.log(_LEVEL_TO_LOGGING[level_key], "[%s] %s", source, message)
        except Exception:
            pass
        timestamp = datetime.now().strftime("%H:%M:%S")
        self.log_entries.append((timestamp, level_key, message))
        dashboard = getattr(self, "dashboard", None)
        if dashboard is not None:
            try:
                dashboard.append_log(timestamp, level_key, message)
            except Exception:
                pass

    def clear_log_view(self) -> None:
        self.log_entries.clear()
        if hasattr(self, "dashboard"):
            self.dashboard.clear_log_display()

    # ================================================================== settings / hotkeys
    def apply_runtime_settings(self, *, hotkeys_changed: bool = True) -> None:
        """Apply saved settings to theme, logging, hotkeys and page labels."""
        app = QApplication.instance()
        if app is not None:
            apply_theme(app, self.cfg.settings["theme"])
            app.setWindowIcon(self._window_icon())
        configure_logging(self.cfg.logs_dir, self.cfg.settings, force=True)
        self._repaint_theme()
        self._register_hotkeys()
        self._update_hotkey_labels()
        self.fishing_page.refresh_static()
        self.dashboard.refresh_theme_colors()
        self._apply_state(self.controller.state.value)
        if self.stats_page.isVisible():
            self.stats_page.refresh()
        self.editor_page.apply_engine_state(self.controller.state.value)

    def _window_icon(self):
        from ui.widgets import make_app_icon

        return make_app_icon()

    def _repaint_theme(self) -> None:
        self.update()
        for widget in self.findChildren(QWidget):
            widget.update()

    def _register_hotkeys(self) -> None:
        hotkeys = self.cfg.settings["hotkeys"]
        bindings = {
            hotkeys["emergency_stop"]: self._hotkey_signals.emergencyStop.emit,
            hotkeys["stop_macro"]: self._hotkey_signals.stopMacro.emit,
            hotkeys["pause_resume"]: self._hotkey_signals.pauseResume.emit,
        }
        ok, message = self.hotkey_manager.start(bindings)
        self.hotkeys_available = ok
        self.hotkey_error = message
        if hasattr(self, "settings_page"):
            self.settings_page.set_hotkey_status(ok, message)
        if not ok:
            self.log_event(message, "warning", source="HOTKEYS")

    def _update_hotkey_labels(self) -> None:
        hotkeys = self.cfg.settings["hotkeys"]
        emergency = display_hotkey(hotkeys["emergency_stop"])
        stop = display_hotkey(hotkeys["stop_macro"])
        pause = display_hotkey(hotkeys["pause_resume"])
        self.emergency_chip.setText(emergency.upper())
        self.header_hotkeys.setText(f"{emergency} Emergency stop  ·  {stop} Stop  ·  {pause} Pause")
        self.sidebar_stop_btn.setToolTip(f"Stop the active macro at once (global hotkey: {emergency}).")

    def reload_after_restore(self) -> None:
        """Reload settings, statistics, macros and templates from disk."""
        self.cfg.settings = self.cfg.load_settings()
        self.controller.reload_stats()
        self.apply_runtime_settings(hotkeys_changed=True)
        self.fishing_page.load_from_settings()
        self.settings_page.load_from_settings()
        self.editor_page.reload_after_restore()
        self.image_page.on_show()
        self._apply_state(self.controller.state.value)
        self.dashboard.on_show()
        if self.stats_page.isVisible():
            self.stats_page.refresh()
        self.log_event("Configuration restored and reloaded from disk.", "success", source="BACKUP")

    # ================================================================== paths / files
    def open_path(self, path: str | Path) -> bool:
        target = Path(path)
        try:
            if not target.exists() and target.suffix == "":
                target.mkdir(parents=True, exist_ok=True)
        except OSError:
            pass
        opened = QDesktopServices.openUrl(QUrl.fromLocalFile(str(target)))
        if not opened:
            self.log_event(f"Could not open '{target}' with the system file browser.", "warning", source="APP")
        return bool(opened)

    def open_log_file(self) -> None:
        path = self.cfg.log_file()
        if path.exists():
            self.open_path(path)
        else:
            self.log_event("No log file exists yet. Opened the logs folder instead.", "info", source="APP")
            self.open_path(self.cfg.logs_dir)

    # ================================================================== close
    def closeEvent(self, event) -> None:  # noqa: N802
        if self.editor_page.has_unsaved_changes():
            answer = QMessageBox.question(
                self,
                "Unsaved macro changes",
                "You have unsaved changes in the Macro Editor. Quit without saving them?",
                QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
                QMessageBox.StandardButton.No,
            )
            if answer != QMessageBox.StandardButton.Yes:
                event.ignore()
                return

        if self.controller.is_active:
            answer = QMessageBox.question(
                self,
                "Macro is running",
                "A macro is running. Stop it and quit VILLADION?",
                QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
                QMessageBox.StandardButton.No,
            )
            if answer != QMessageBox.StandardButton.Yes:
                event.ignore()
                return
            self.log_event("Closing: stopping the active macro.", "warning", source="APP")
            try:
                self.controller.engine.stop("Stopped: application closing.")
                self.controller.shutdown(3.0)
            except Exception:
                log.exception("Could not stop the engine cleanly during close")

        try:
            self.image_page.shutdown()
        except Exception:
            log.exception("Could not stop the image test thread cleanly")
        self.hotkey_manager.stop()

        if self.cfg.settings["startup"].get("keep_last_page", True):
            try:
                self.cfg.settings["ui"]["last_page"] = self._current_page or "Dashboard"
                self.cfg.save_settings(self.cfg.settings)
            except Exception:
                log.exception("Could not save the last page")
        log.info("VILLADION closing.")
        if self.cfg.settings["startup"].get("backup_on_exit", True):
            self.cfg.auto_backup("exit")
        event.accept()
