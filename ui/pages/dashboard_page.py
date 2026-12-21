"""Dashboard: live session status, quick controls, resources and execution log."""

from __future__ import annotations

import html
import os
import sys
from collections import deque
from typing import Any

import psutil
from PySide6.QtCore import Qt, QTimer, Signal
from PySide6.QtWidgets import (
    QHBoxLayout,
    QLabel,
    QPlainTextEdit,
    QProgressBar,
    QVBoxLayout,
    QWidget,
)

from ui.pages.base import BasePage
from ui.theme import colors
from ui.widgets import GlassCard, MetricCard, caps_label, hint_label, make_button
from utils.formatting import format_clock, truncate

_LEVEL_COLORS = {
    "debug": "#7c8ea6",
    "action": "#7dd3fc",
    "info": "#a9c1da",
    "success": "#6ee7b7",
    "warning": "#fcd34d",
    "error": "#fca5a5",
}
_LEVEL_LABELS = {
    "debug": "DEBUG",
    "action": "ACTION",
    "info": "INFO",
    "success": "OK",
    "warning": "WARN",
    "error": "ERROR",
}


class DashboardPage(BasePage):
    """Overview page with six required live values and the execution log."""

    def __init__(self, main: Any) -> None:
        super().__init__(main)
        self._state = "stopped"
        self._tick_count = 0

        layout = QVBoxLayout(self)
        layout.setContentsMargins(0, 0, 4, 8)
        layout.setSpacing(14)

        # ---------------------------------------------------------- metric row
        metrics = QHBoxLayout()
        metrics.setSpacing(14)
        self.card_status = MetricCard("Macro status", "Stopped", "No active session")
        self.card_active = MetricCard("Active macro", "—", "Start a macro to begin")
        self.card_session = MetricCard("Session duration", "00:00:00", "Since the last start")
        self.card_cycles = MetricCard("Automation cycles", "0", "0 cycles all time")
        for card in (self.card_status, self.card_active, self.card_session, self.card_cycles):
            metrics.addWidget(card, 1)
        layout.addLayout(metrics)

        # ---------------------------------------------------------- session + system
        middle = QHBoxLayout()
        middle.setSpacing(14)

        active_card = GlassCard(padding=18)
        active_card.setMinimumHeight(212)
        head = QHBoxLayout()
        head.setContentsMargins(0, 0, 0, 0)
        active_title = QLabel("Active Macro")
        active_title.setObjectName("h2")
        head.addWidget(active_title)
        head.addStretch(1)
        self.controls_chip = QLabel("IDLE")
        self.controls_chip.setObjectName("hintChip")
        head.addWidget(self.controls_chip)
        active_card.body.addLayout(head)

        self.active_name = QLabel("No macro is running")
        self.active_name.setObjectName("bigValue")
        active_card.body.addWidget(self.active_name)
        self.active_desc = QLabel("Start the fishing workflow from this page or the Fishing Macro page.")
        self.active_desc.setObjectName("muted")
        self.active_desc.setWordWrap(True)
        self.active_desc.setMaximumHeight(36)
        active_card.body.addWidget(self.active_desc)

        detail_row = QHBoxLayout()
        detail_row.setContentsMargins(0, 0, 0, 0)
        detail_row.setSpacing(22)
        self.last_exec_label = QLabel("Idle")
        self.last_exec_label.setObjectName("fieldLabel")
        self.last_exec_label.setWordWrap(True)
        self.last_exec_caption = caps_label("Last execution", "smallCaps")
        left_detail = QVBoxLayout()
        left_detail.setSpacing(2)
        left_detail.addWidget(self.last_exec_caption)
        left_detail.addWidget(self.last_exec_label)
        detail_row.addLayout(left_detail, 3)

        self.progress_value = QLabel("—")
        self.progress_value.setObjectName("fieldLabel")
        progress_box = QVBoxLayout()
        progress_box.setSpacing(2)
        progress_box.addWidget(caps_label("Cycle progress", "smallCaps"))
        progress_box.addWidget(self.progress_value)
        detail_row.addLayout(progress_box, 1)
        active_card.body.addLayout(detail_row)
        active_card.body.addStretch(1)

        buttons = QHBoxLayout()
        buttons.setSpacing(10)
        self.btn_start = make_button("Start Fishing", "primary")
        self.btn_start.setToolTip("Start the workflow configured on the Fishing Macro page.")
        self.btn_start.clicked.connect(self.main.start_fishing_from_form)
        self.btn_pause = make_button("Pause")
        self.btn_pause.clicked.connect(self.main.pause_resume)
        self.btn_stop = make_button("Stop Macro", "danger")
        self.btn_stop.clicked.connect(self.main.stop_macro)
        buttons.addWidget(self.btn_start)
        buttons.addWidget(self.btn_pause)
        buttons.addWidget(self.btn_stop)
        buttons.addStretch(1)
        active_card.body.addLayout(buttons)
        middle.addWidget(active_card, 5)

        system_card = GlassCard(padding=18)
        system_card.setMinimumHeight(212)
        sys_head = QHBoxLayout()
        sys_head.setContentsMargins(0, 0, 0, 0)
        sys_title = QLabel("System")
        sys_title.setObjectName("h2")
        sys_head.addWidget(sys_title)
        sys_head.addStretch(1)
        self.resource_chip = QLabel("LIVE")
        self.resource_chip.setObjectName("hintChip")
        sys_head.addWidget(self.resource_chip)
        system_card.body.addLayout(sys_head)
        system_card.body.addSpacing(2)

        cpu_row = QHBoxLayout()
        cpu_row.addWidget(caps_label("CPU load", "fieldLabel"))
        cpu_row.addStretch(1)
        self.cpu_value = QLabel("—")
        self.cpu_value.setObjectName("monoValue")
        cpu_row.addWidget(self.cpu_value)
        system_card.body.addLayout(cpu_row)
        self.cpu_bar = QProgressBar()
        self.cpu_bar.setRange(0, 100)
        self.cpu_bar.setTextVisible(False)
        self.cpu_bar.setFixedHeight(6)
        system_card.body.addWidget(self.cpu_bar)

        mem_row = QHBoxLayout()
        mem_row.addWidget(caps_label("Memory load", "fieldLabel"))
        mem_row.addStretch(1)
        self.mem_value = QLabel("—")
        self.mem_value.setObjectName("monoValue")
        mem_row.addWidget(self.mem_value)
        system_card.body.addLayout(mem_row)
        self.mem_bar = QProgressBar()
        self.mem_bar.setRange(0, 100)
        self.mem_bar.setTextVisible(False)
        self.mem_bar.setFixedHeight(6)
        system_card.body.addWidget(self.mem_bar)
        self.mem_note = hint_label("Reading system resources…")
        system_card.body.addWidget(self.mem_note)
        system_card.body.addStretch(1)
        runtime_line = f"Python {sys.version_info.major}.{sys.version_info.minor} · process {os.getpid()}"
        self.pid_label = hint_label(runtime_line, word_wrap=False)
        system_card.body.addWidget(self.pid_label)
        middle.addWidget(system_card, 4)
        layout.addLayout(middle)

        # ---------------------------------------------------------- execution log
        log_card = GlassCard(padding=18)
        log_head = QHBoxLayout()
        log_head.setContentsMargins(0, 0, 0, 0)
        log_title = QLabel("Execution Log")
        log_title.setObjectName("h2")
        log_head.addWidget(log_title)
        log_head.addStretch(1)
        clear_btn = make_button("Clear view", "ghost", small=True)
        clear_btn.setToolTip("Clear the log shown in the app. Log files on disk are not changed.")
        clear_btn.clicked.connect(self._clear_view)
        open_btn = make_button("Open log file", "ghost", small=True)
        open_btn.clicked.connect(self.main.open_log_file)
        log_head.addWidget(clear_btn)
        log_head.addWidget(open_btn)
        log_card.body.addLayout(log_head)

        self.log_view = QPlainTextEdit()
        self.log_view.setObjectName("logView")
        self.log_view.setReadOnly(True)
        self.log_view.setUndoRedoEnabled(False)
        self.log_view.setLineWrapMode(QPlainTextEdit.LineWrapMode.NoWrap)
        self.log_view.setMinimumHeight(138)
        self.log_view.setMaximumHeight(190)
        self.log_view.document().setMaximumBlockCount(400)
        self.log_view.setPlainText("Execution log is empty. Start a macro to see events here.")
        log_card.body.addWidget(self.log_view)
        layout.addWidget(log_card)
        layout.addStretch(1)

        self._timer = QTimer(self)
        self._timer.setInterval(1000)
        self._timer.timeout.connect(self._tick)
        self._has_log_lines = False
        try:
            psutil.cpu_percent(interval=None)
            self._process = psutil.Process()
        except Exception:
            self._process = None
        self.refresh_theme_colors()
        self.apply_engine_state("stopped")
        self._update_system()

    # ------------------------------------------------------------------ lifecycle
    def showEvent(self, event) -> None:  # noqa: N802
        super().showEvent(event)
        self.on_show()
        self._timer.start()

    def hideEvent(self, event) -> None:  # noqa: N802
        self._timer.stop()
        super().hideEvent(event)

    def on_show(self) -> None:
        self._tick_count = 0
        self.apply_engine_state(self.controller.state.value)
        self._update_system()
        self._update_log_from_main()

    def refresh_theme_colors(self) -> None:
        c = colors()
        self.card_status.set_dot(c["accent"] if self._state == "stopped" else self._state_color(self._state))
        for card in (self.card_active, self.card_session, self.card_cycles, self.card_status):
            card.update()

    @staticmethod
    def _state_color(state: str) -> str:
        c = colors()
        return {
            "running": c["success"],
            "paused": c["warning"],
            "starting": c["warning"],
            "stopped": c["muted"],
        }.get(state, c["muted"])

    # ------------------------------------------------------------------ timer
    def _tick(self) -> None:
        self._tick_count += 1
        self._refresh_live()
        if self._tick_count % 2 == 1:
            self._update_system()

    def _refresh_live(self) -> None:
        engine = self.controller.engine
        state = engine.state.value
        active = state != "stopped"
        macro = engine.active_macro
        elapsed = self.controller.elapsed_seconds()
        cycles = self.controller.cycle_count()
        limit = engine.cycle_limit if active else (macro.repeat_count if macro is not None else 0)

        self.card_session.set_value(format_clock(elapsed), "Running time without pauses" if active else "Last session duration")
        all_time = self.controller.stats.total_cycles
        self.card_cycles.set_value(f"{cycles:,}", f"{all_time:,} cycles all time")
        last_status = engine.last_status or "Idle"
        self.card_status.set_value(
            {"running": "Running", "paused": "Paused", "starting": "Starting", "stopped": "Stopped"}.get(state, "Stopped"),
            truncate(last_status, 46),
        )
        self.last_exec_label.setText(truncate(last_status, 90))
        self.last_exec_label.setToolTip(last_status)
        if active and macro is not None:
            self.active_name.setText(macro.name)
            self.active_desc.setText(macro.description or "No description.")
            self.progress_value.setText("Unlimited" if limit == 0 else f"{cycles} / {limit} cycles")
        elif macro is not None:
            self.active_name.setText("No macro is running")
            self.active_desc.setText(f"Last macro: {macro.name}. Use Start Fishing or open the Macro Editor to run it again.")
            self.progress_value.setText(f"{cycles} cycles completed")
        else:
            self.progress_value.setText("—")
        self.card_active.set_value(truncate(macro.name, 28) if (active and macro is not None) else "—", (macro.description if (active and macro is not None) else "Start a macro to begin") or "No description")
        self.card_active.sub_label.setToolTip(macro.description if macro is not None else "")

    def _update_system(self) -> None:
        try:
            cpu = psutil.cpu_percent(interval=None)
            mem = psutil.virtual_memory()
            rss_mb = (self._process or psutil.Process()).memory_info().rss / (1024 * 1024)
            share = (rss_mb / (mem.total / (1024 * 1024)) * 100) if mem.total else 0.0
            self.cpu_value.setText(f"{cpu:.0f}%")
            self.cpu_bar.setValue(max(0, min(100, int(round(cpu)))))
            self.mem_value.setText(f"{mem.percent:.0f}%")
            self.mem_bar.setValue(max(0, min(100, int(round(mem.percent)))))
            self.mem_note.setText(f"VILLADION uses {rss_mb:.0f} MB of RAM ({share:.1f}% of system memory).")
        except Exception as exc:
            self.cpu_value.setText("—")
            self.mem_value.setText("—")
            self.mem_note.setText(f"Resource usage is unavailable: {exc}")

    # ------------------------------------------------------------------ engine events
    def apply_engine_state(self, state: str) -> None:
        self._state = state
        active = state != "stopped"
        self.controls_chip.setText({"running": "ACTIVE", "paused": "PAUSED", "starting": "ARMING", "stopped": "IDLE"}.get(state, "IDLE"))
        self.card_status.set_dot(self._state_color(state))
        self.btn_start.setEnabled(not active)
        self.btn_pause.setEnabled(state in ("running", "paused"))
        self.btn_pause.setText("Resume" if state == "paused" else "Pause")
        self.btn_stop.setEnabled(active)
        self._refresh_live()

    def apply_engine_status(self, message: str, level: str) -> None:
        self.last_exec_label.setText(truncate(message, 90))
        self.last_exec_label.setToolTip(message)

    # ------------------------------------------------------------------ execution log
    def append_log(self, timestamp: str, level: str, message: str) -> None:
        if not self._has_log_lines:
            self.log_view.clear()
            self._has_log_lines = True
        self.log_view.appendHtml(self._format_line(timestamp, level, message))

    @staticmethod
    def _format_line(timestamp: str, level: str, message: str) -> str:
        level_key = level if level in _LEVEL_COLORS else "info"
        color = _LEVEL_COLORS[level_key]
        label = _LEVEL_LABELS[level_key]
        text_color = "#e6f0fb" if level_key in ("error", "warning") else "#a9c1da"
        safe_text = html.escape(message).replace("\n", "<br>")
        return (
            f'<span style="color:#63768d">[{html.escape(timestamp)}]</span> '
            f'<span style="color:{color}">{label:<5}</span> '
            f'<span style="color:{text_color}">{safe_text}</span>'
        )

    def _update_log_from_main(self) -> None:
        entries: deque = self.main.log_entries
        self.log_view.clear()
        self._has_log_lines = bool(entries)
        if not entries:
            self.log_view.setPlainText("Execution log is empty. Start a macro to see events here.")
            return
        for timestamp, level, message in entries:
            self.log_view.appendHtml(self._format_line(timestamp, level, message))

    def _clear_view(self) -> None:
        self.main.clear_log_view()

    def clear_log_display(self) -> None:
        self.log_view.clear()
        self._has_log_lines = False
        self.log_view.setPlainText("Execution log is empty. Start a macro to see events here.")
