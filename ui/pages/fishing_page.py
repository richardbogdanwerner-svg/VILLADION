"""Fishing Macro page: workflow settings and run controls."""

from __future__ import annotations

import copy
from typing import Any

from PySide6.QtCore import Qt, QTimer
from PySide6.QtWidgets import (
    QGridLayout,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QMessageBox,
    QProgressBar,
    QVBoxLayout,
    QWidget,
)

from automation.fishing import FISHING_MACRO_NAME, describe_fishing_steps
from config.defaults import DEFAULT_SETTINGS, KEY_NAME_RE
from ui.pages.base import BasePage
from ui.widgets import (
    GlassCard,
    StatusPill,
    ToggleSwitch,
    caps_label,
    field_label,
    hint_label,
    line_edit,
    make_button,
    number_spin,
)
from utils.formatting import format_clock, truncate


def _key_display(key: str) -> str:
    text = str(key or "?")
    return text.upper() if len(text) == 1 else text


class FishingPage(BasePage):
    """Configure cast/reel keys and delays, then run the generated macro."""

    def __init__(self, main: Any) -> None:
        super().__init__(main)
        self._state = "stopped"
        self._loading = False
        self._dirty = False

        root = QHBoxLayout(self)
        root.setContentsMargins(0, 0, 4, 8)
        root.setSpacing(14)

        # ============================================================ left column
        left = QVBoxLayout()
        left.setSpacing(14)
        settings_card = GlassCard(padding=18)
        head = QHBoxLayout()
        head.setContentsMargins(0, 0, 0, 0)
        title = QLabel("Workflow Settings")
        title.setObjectName("h2")
        head.addWidget(title)
        head.addStretch(1)
        chip = QLabel("LIVE CONFIG")
        chip.setObjectName("hintChip")
        head.addWidget(chip)
        settings_card.body.addLayout(head)
        settings_card.body.addWidget(
            hint_label("One cycle taps the cast key, waits, holds the reel key, waits, then repeats. Ranges pick a random delay on every pass.")
        )
        settings_card.body.addSpacing(2)

        key_grid = QGridLayout()
        key_grid.setHorizontalSpacing(12)
        key_grid.setVerticalSpacing(6)
        key_grid.addWidget(field_label("Cast key"), 0, 0)
        key_grid.addWidget(field_label("Reel key"), 0, 1)
        self.cast_key = line_edit("For example: 1")
        self.reel_key = line_edit("For example: 1 or e")
        self.cast_key.setMaxLength(24)
        self.reel_key.setMaxLength(24)
        key_grid.addWidget(self.cast_key, 1, 0)
        key_grid.addWidget(self.reel_key, 1, 1)
        key_grid.setColumnStretch(0, 1)
        key_grid.setColumnStretch(1, 1)
        settings_card.body.addLayout(key_grid)
        settings_card.body.addWidget(hint_label("Use a single key name: 1, e, space, enter, shift, f1. Letter keys work here because this page has no global start hotkey."))

        range_grid = QGridLayout()
        range_grid.setHorizontalSpacing(10)
        range_grid.setVerticalSpacing(8)
        range_grid.addWidget(field_label("Delay range"), 0, 0)
        min_cap = caps_label("Minimum", "fieldHint")
        max_cap = caps_label("Maximum", "fieldHint")
        min_cap.setAlignment(Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter)
        max_cap.setAlignment(Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter)
        range_grid.addWidget(min_cap, 0, 1)
        range_grid.addWidget(max_cap, 0, 2)

        self.cast_min = number_spin(0.0, 600.0, 1.5, step=0.1, decimals=2, suffix=" s", minimum_width=108)
        self.cast_max = number_spin(0.0, 600.0, 2.5, step=0.1, decimals=2, suffix=" s", minimum_width=108)
        self.reel_min = number_spin(0.01, 600.0, 0.8, step=0.1, decimals=2, suffix=" s", minimum_width=108)
        self.reel_max = number_spin(0.01, 600.0, 1.5, step=0.1, decimals=2, suffix=" s", minimum_width=108)
        self.cycle_min = number_spin(0.0, 600.0, 0.8, step=0.1, decimals=2, suffix=" s", minimum_width=108)
        self.cycle_max = number_spin(0.0, 600.0, 1.4, step=0.1, decimals=2, suffix=" s", minimum_width=108)
        rows = [
            ("Bite wait", self.cast_min, self.cast_max),
            ("Reel hold", self.reel_min, self.reel_max),
            ("Recover delay", self.cycle_min, self.cycle_max),
        ]
        for row_index, (label_text, low, high) in enumerate(rows, start=1):
            range_grid.addWidget(field_label(label_text), row_index, 0)
            range_grid.addWidget(low, row_index, 1)
            range_grid.addWidget(high, row_index, 2)
        range_grid.setColumnStretch(0, 1)
        settings_card.body.addLayout(range_grid)
        settings_card.body.addWidget(hint_label("The reel key is held down for the Reel hold time, then released. Stop and Pause release it immediately."))

        option_grid = QGridLayout()
        option_grid.setHorizontalSpacing(10)
        option_grid.setVerticalSpacing(4)
        self.randomize_toggle = ToggleSwitch()
        self.randomize_toggle.setAccessibleName("Randomize delays within range")
        option_grid.addWidget(self.randomize_toggle, 0, 0, Qt.AlignmentFlag.AlignTop)
        option_text = QVBoxLayout()
        option_text.setSpacing(1)
        option_text.addWidget(field_label("Randomize delays within each range"))
        option_text.addWidget(hint_label("Off: each range uses its minimum value as a fixed delay."))
        option_grid.addLayout(option_text, 0, 1)
        self.repeat_spin = number_spin(0, 100000, 0, step=1, decimals=0, minimum_width=96)
        option_grid.addWidget(field_label("Repeat count"), 1, 0, Qt.AlignmentFlag.AlignVCenter)
        repeat_text = QVBoxLayout()
        repeat_text.setSpacing(1)
        repeat_text.addWidget(self.repeat_spin, 0, Qt.AlignmentFlag.AlignLeft)
        repeat_text.addWidget(hint_label("0 = unlimited (run until you stop it). 1 = one cycle."))
        option_grid.addLayout(repeat_text, 1, 1)
        option_grid.setColumnStretch(1, 1)
        settings_card.body.addLayout(option_grid)
        settings_card.body.addSpacing(2)

        actions = QHBoxLayout()
        actions.setSpacing(10)
        save_btn = make_button("Save Settings", "primary")
        save_btn.clicked.connect(self._on_save)
        reset_btn = make_button("Reset Defaults", "ghost")
        reset_btn.clicked.connect(self._on_reset)
        actions.addWidget(save_btn)
        actions.addWidget(reset_btn)
        actions.addStretch(1)
        settings_card.body.addLayout(actions)
        self.save_status = QLabel("")
        self.save_status.setObjectName("fieldHint")
        settings_card.body.addWidget(self.save_status)
        left.addWidget(settings_card)
        left.addStretch(1)

        # ============================================================ right column
        right = QVBoxLayout()
        right.setSpacing(14)

        run_card = GlassCard(padding=18)
        run_head = QHBoxLayout()
        run_head.setContentsMargins(0, 0, 0, 0)
        run_title = QLabel("Run Control")
        run_title.setObjectName("h2")
        run_head.addWidget(run_title)
        run_head.addStretch(1)
        self.status_pill = StatusPill("stopped")
        run_head.addWidget(self.status_pill)
        run_card.body.addLayout(run_head)

        macro_name = QLabel(FISHING_MACRO_NAME)
        macro_name.setObjectName("bigValue")
        run_card.body.addWidget(macro_name)
        run_card.body.addWidget(hint_label("Generated from the settings on this page. It is not saved into the macro library unless you create it in the Macro Editor."))

        cycle_row = QHBoxLayout()
        cycle_row.setContentsMargins(0, 4, 0, 0)
        cycle_row.setSpacing(8)
        self.cycle_value = QLabel("0")
        self.cycle_value.setObjectName("bigValue")
        cycle_row.addWidget(self.cycle_value)
        cycle_caption = QVBoxLayout()
        cycle_caption.setSpacing(0)
        cycle_caption.addWidget(caps_label("Cycles completed", "smallCaps"))
        self.cycle_limit_label = QLabel("Unlimited")
        self.cycle_limit_label.setObjectName("muted")
        cycle_caption.addWidget(self.cycle_limit_label)
        cycle_row.addLayout(cycle_caption, 1)
        self.session_value = QLabel("00:00:00")
        self.session_value.setObjectName("monoValue")
        cycle_row.addWidget(self.session_value, 0, Qt.AlignmentFlag.AlignBottom)
        run_card.body.addLayout(cycle_row)

        self.progress = QProgressBar()
        self.progress.setRange(0, 1)
        self.progress.setValue(0)
        self.progress.setTextVisible(False)
        self.progress.setFixedHeight(6)
        run_card.body.addWidget(self.progress)

        event_row = QHBoxLayout()
        event_row.setContentsMargins(0, 6, 0, 0)
        event_row.setSpacing(10)
        event_caption = caps_label("Last event", "smallCaps")
        event_caption.setMinimumWidth(74)
        event_row.addWidget(event_caption)
        self.last_event_label = QLabel("Idle")
        self.last_event_label.setObjectName("fieldHint")
        self.last_event_label.setWordWrap(True)
        event_row.addWidget(self.last_event_label, 1)
        run_card.body.addLayout(event_row)

        run_buttons = QHBoxLayout()
        run_buttons.setSpacing(10)
        self.btn_start = make_button("Start Macro", "primary")
        self.btn_start.clicked.connect(self.main.start_fishing_from_form)
        self.btn_pause = make_button("Pause")
        self.btn_pause.clicked.connect(self.main.pause_resume)
        self.btn_stop = make_button("Stop", "danger")
        self.btn_stop.clicked.connect(self.main.stop_macro)
        run_buttons.addWidget(self.btn_start, 1)
        run_buttons.addWidget(self.btn_pause)
        run_buttons.addWidget(self.btn_stop)
        run_card.body.addLayout(run_buttons)

        self.countdown_hint = hint_label("")
        run_card.body.addWidget(self.countdown_hint)
        self.focus_chip = QLabel("")
        self.focus_chip.setObjectName("warnChip")
        self.focus_chip.setWordWrap(True)
        run_card.body.addWidget(self.focus_chip)
        right.addWidget(run_card)

        blueprint_card = GlassCard(padding=18)
        bp_head = QHBoxLayout()
        bp_head.setContentsMargins(0, 0, 0, 0)
        bp_title = QLabel("Cycle Blueprint")
        bp_title.setObjectName("h2")
        bp_head.addWidget(bp_title)
        bp_head.addStretch(1)
        bp_chip = QLabel("4 STEPS")
        bp_chip.setObjectName("hintChip")
        bp_head.addWidget(bp_chip)
        blueprint_card.body.addLayout(bp_head)
        self._step_widgets: list[tuple[QLabel, QLabel, QLabel]] = []
        for _ in range(4):
            row = QHBoxLayout()
            row.setContentsMargins(0, 0, 0, 0)
            row.setSpacing(10)
            number = QLabel("01")
            number.setFixedWidth(24)
            number.setStyleSheet("color: #22d3ee; font-weight: 700; font-size: 11px;")
            number.setProperty("class", "stepNumber")
            title_label = QLabel("")
            title_label.setObjectName("fieldLabel")
            title_label.setFixedWidth(86)
            detail_label = QLabel("")
            detail_label.setObjectName("muted")
            detail_label.setWordWrap(True)
            row.addWidget(number, 0, Qt.AlignmentFlag.AlignTop)
            row.addWidget(title_label, 0, Qt.AlignmentFlag.AlignTop)
            row.addWidget(detail_label, 1)
            blueprint_card.body.addLayout(row)
            self._step_widgets.append((number, title_label, detail_label))
        right.addWidget(blueprint_card)
        right.addStretch(1)

        root.addLayout(left, 11)
        root.addLayout(right, 9)

        # ---------------------------------------------------------- wiring
        for edit in (self.cast_key, self.reel_key):
            edit.textChanged.connect(self._on_field_changed)
        for spin in (
            self.cast_min,
            self.cast_max,
            self.reel_min,
            self.reel_max,
            self.cycle_min,
            self.cycle_max,
            self.repeat_spin,
        ):
            spin.valueChanged.connect(self._on_field_changed)
        self.randomize_toggle.toggled.connect(self._on_field_changed)

        self._timer = QTimer(self)
        self._timer.setInterval(500)
        self._timer.timeout.connect(self._refresh_live)

        self.load_from_settings()
        self.apply_engine_state("stopped")

    # ------------------------------------------------------------------ lifecycle
    def showEvent(self, event) -> None:  # noqa: N802
        super().showEvent(event)
        self.on_show()

    def hideEvent(self, event) -> None:  # noqa: N802
        self._timer.stop()
        super().hideEvent(event)

    def on_show(self) -> None:
        self.refresh_static()
        self.apply_engine_state(self.controller.state.value)

    # ------------------------------------------------------------------ configuration
    def _set_spin(self, spin: Any, value: float) -> None:
        spin.blockSignals(True)
        if isinstance(value, float) and not value.is_integer():
            spin.setValue(value)
        else:
            spin.setValue(value)
        spin.blockSignals(False)

    def load_from_settings(self) -> None:
        config = self.cfg.settings["fishing"]
        self._loading = True
        self.cast_key.setText(config["cast_key"])
        self.reel_key.setText(config["reel_key"])
        self.cast_min.setValue(float(config["cast_delay_min"]))
        self.cast_max.setValue(float(config["cast_delay_max"]))
        self.reel_min.setValue(float(config["reel_hold_min"]))
        self.reel_max.setValue(float(config["reel_hold_max"]))
        self.cycle_min.setValue(float(config["cycle_delay_min"]))
        self.cycle_max.setValue(float(config["cycle_delay_max"]))
        self.repeat_spin.setValue(int(config["repeat_count"]))
        self.randomize_toggle.set_value(bool(config["randomize"]))
        self._loading = False
        self._dirty = False
        self.save_status.setText("")
        self.refresh_static()
        self._refresh_blueprint()
        self._refresh_live()

    def _on_field_changed(self, *args: Any) -> None:
        if self._loading:
            return
        self._dirty = True
        self.save_status.setText("Unsaved changes — press Save Settings or Start Macro to keep them.")
        self._refresh_blueprint()
        if self._state == "stopped":
            self._refresh_live()

    def _read_form(self) -> dict[str, Any]:
        return {
            "cast_key": self.cast_key.text().strip(),
            "reel_key": self.reel_key.text().strip(),
            "cast_delay_min": round(float(self.cast_min.value()), 3),
            "cast_delay_max": round(float(self.cast_max.value()), 3),
            "reel_hold_min": round(float(self.reel_min.value()), 3),
            "reel_hold_max": round(float(self.reel_max.value()), 3),
            "cycle_delay_min": round(float(self.cycle_min.value()), 3),
            "cycle_delay_max": round(float(self.cycle_max.value()), 3),
            "randomize": bool(self.randomize_toggle.value()),
            "repeat_count": int(self.repeat_spin.value()),
        }

    def collect_config(self) -> dict[str, Any] | None:
        """Read and validate the form. Shows a message and returns None on error."""
        config = self._read_form()
        for label_text, widget in (("Cast key", self.cast_key), ("Reel key", self.reel_key)):
            if not KEY_NAME_RE.match(config["cast_key" if widget is self.cast_key else "reel_key"]):
                QMessageBox.warning(
                    self,
                    "Check the key name",
                    f"{label_text} is empty or invalid.\n\nUse a single PyAutoGUI key name such as 1, e, space, enter, shift or f1.",
                )
                widget.setFocus()
                widget.selectAll()
                return None
        ranges = (
            ("Bite wait", "cast_delay_min", "cast_delay_max", self.cast_min, self.cast_max),
            ("Reel hold", "reel_hold_min", "reel_hold_max", self.reel_min, self.reel_max),
            ("Recover delay", "cycle_delay_min", "cycle_delay_max", self.cycle_min, self.cycle_max),
        )
        for label_text, low_key, high_key, low_widget, high_widget in ranges:
            if config[low_key] > config[high_key]:
                QMessageBox.warning(
                    self,
                    "Check the delay range",
                    f"{label_text}: the minimum ({config[low_key]:.2f} s) is greater than the maximum ({config[high_key]:.2f} s). "
                    "Lower the minimum or raise the maximum.",
                )
                low_widget.setFocus()
                return None
        return config

    def save_config_to_settings(self, config: dict[str, Any], *, silent: bool = False) -> bool:
        new_settings = copy.deepcopy(self.cfg.settings)
        new_settings["fishing"] = copy.deepcopy(config)
        try:
            self.cfg.save_settings(new_settings)
        except Exception as exc:
            message = f"Could not save the fishing settings: {exc}"
            self.main.log_event(message, "error")
            if not silent:
                QMessageBox.warning(self, "Could not save settings", message)
            self.save_status.setText("Settings could not be saved.")
            return False
        self._dirty = False
        self.save_status.setText("Settings saved.")
        if not silent:
            self.main.log_event("Fishing settings saved.", "info")
        return True

    def _on_save(self) -> None:
        config = self.collect_config()
        if config is None:
            return
        self.save_config_to_settings(config, silent=False)

    def _on_reset(self) -> None:
        defaults = copy.deepcopy(DEFAULT_SETTINGS["fishing"])
        self._loading = True
        self.cast_key.setText(defaults["cast_key"])
        self.reel_key.setText(defaults["reel_key"])
        self.cast_min.setValue(defaults["cast_delay_min"])
        self.cast_max.setValue(defaults["cast_delay_max"])
        self.reel_min.setValue(defaults["reel_hold_min"])
        self.reel_max.setValue(defaults["reel_hold_max"])
        self.cycle_min.setValue(defaults["cycle_delay_min"])
        self.cycle_max.setValue(defaults["cycle_delay_max"])
        self.repeat_spin.setValue(defaults["repeat_count"])
        self.randomize_toggle.set_value(defaults["randomize"])
        self._loading = False
        self._dirty = True
        self.save_status.setText("Defaults loaded — press Save Settings to keep them.")
        self._refresh_blueprint()
        if self._state == "stopped":
            self._refresh_live()

    # ------------------------------------------------------------------ display
    def _refresh_blueprint(self) -> None:
        config = self._read_form()
        config["cast_key"] = config["cast_key"] or "?"
        config["reel_key"] = config["reel_key"] or "?"
        steps = describe_fishing_steps(config, _key_display)
        for index, ((number, title, detail), (step_title, step_detail)) in enumerate(zip(self._step_widgets, steps)):
            number.setText(f"{index + 1:02d}")
            title.setText(step_title)
            detail.setText(step_detail)

    def refresh_static(self) -> None:
        """Refresh labels that depend on saved settings (focus guard, countdown)."""
        from ui.theme import colors

        accent = colors()["accent"]
        for number, _, _ in self._step_widgets:
            number.setStyleSheet(f"color: {accent}; font-weight: 700; font-size: 11px;")
        safety = self.cfg.settings["safety"]
        countdown = int(safety.get("start_countdown_seconds", 0))
        if countdown > 0:
            self.countdown_hint.setText(
                f"Start waits {countdown} s so you can switch to the game window. Press the emergency stop key at any time."
            )
        else:
            self.countdown_hint.setText("The start countdown is off. Press the emergency stop key at any time.")
        target = str(safety.get("target_window_title", "")).strip()
        pause_on_loss = bool(safety.get("pause_on_focus_loss", True))
        if not self.controller.engine.focus_guard_supported:
            self.focus_chip.setText(
                "Focus guard is available on Windows only and is not active here. Inputs follow the current mouse and keyboard focus."
            )
        elif pause_on_loss and target:
            self.focus_chip.setText(f"Focus guard armed: input pauses when the foreground window is not '{target}'.")
        else:
            self.focus_chip.setText("Focus guard is off. Inputs are sent to whichever window has focus.")

    def _refresh_live(self) -> None:
        engine = self.controller.engine
        state = self._state
        active = state != "stopped"
        cycles = self.controller.cycle_count()
        limit = engine.cycle_limit if active else int(self.repeat_spin.value())
        self.cycle_value.setText(f"{cycles:,}" if active or cycles else "0")
        self.session_value.setText(format_clock(self.controller.elapsed_seconds()))
        if limit > 0:
            self.cycle_limit_label.setText(f"of {limit:,} in this run")
            if active:
                self.progress.setRange(0, limit)
                self.progress.setValue(min(cycles, limit))
            elif cycles:
                self.progress.setRange(0, limit)
                self.progress.setValue(min(cycles, limit))
            else:
                self.progress.setRange(0, max(1, limit))
                self.progress.setValue(0)
        else:
            self.cycle_limit_label.setText("Unlimited" if active or not cycles else "Previous run was unlimited")
            self.progress.setRange(0, 1)
            self.progress.setValue(0)
        if state == "starting":
            self.last_event_label.setText(engine.last_status or "Starting…")
        elif state != "stopped":
            self.last_event_label.setText(truncate(engine.last_status, 140))
        else:
            self.last_event_label.setText(truncate(engine.last_status, 140))
        self.last_event_label.setToolTip(engine.last_status)

    def apply_engine_state(self, state: str) -> None:
        self._state = state
        active = state != "stopped"
        self.status_pill.set_state(state)
        self.btn_start.setEnabled(state == "stopped")
        self.btn_pause.setEnabled(state in ("running", "paused"))
        self.btn_pause.setText("Resume" if state == "paused" else "Pause")
        self.btn_stop.setEnabled(active)
        if active and self.isVisible():
            if not self._timer.isActive():
                self._timer.start()
        else:
            self._timer.stop()
        self._refresh_live()

    def apply_engine_status(self, message: str, level: str) -> None:
        self.last_event_label.setText(truncate(message, 140))
        self.last_event_label.setToolTip(message)
