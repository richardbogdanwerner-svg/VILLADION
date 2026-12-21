"""Statistics page: totals, per-macro table, 14-day chart and recent sessions."""

from __future__ import annotations

from datetime import date
from typing import Any

from PySide6.QtCore import QRectF, Qt
from PySide6.QtGui import QColor, QFont, QLinearGradient, QPainter, QPainterPath, QPen
from PySide6.QtWidgets import (
    QAbstractItemView,
    QHBoxLayout,
    QHeaderView,
    QLabel,
    QMessageBox,
    QSizePolicy,
    QTableWidget,
    QTableWidgetItem,
    QVBoxLayout,
    QWidget,
)

from ui.pages.base import BasePage
from ui.theme import colors, qcolor
from ui.widgets import GlassCard, MetricCard, hint_label, make_button
from utils.formatting import format_clock, format_local_datetime, format_runtime, truncate


class DailyBarChart(QWidget):
    """Lightweight custom-painted bar chart for the last 14 days."""

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._series: list[dict[str, Any]] = []
        self.setMinimumHeight(176)
        self.setSizePolicy(QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Expanding)

    def set_data(self, series: list[dict[str, Any]]) -> None:
        self._series = list(series)
        self.update()

    def paintEvent(self, event) -> None:  # noqa: N802
        painter = QPainter(self)
        painter.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        theme = colors()
        width, height = float(self.width()), float(self.height())
        if not self._series:
            painter.setPen(qcolor(theme["muted"]))
            painter.drawText(self.rect(), Qt.AlignmentFlag.AlignCenter, "No activity recorded yet.")
            painter.end()
            return

        left, right, top, bottom = 6.0, 6.0, 20.0, 22.0
        plot_width = max(10.0, width - left - right)
        plot_height = max(10.0, height - top - bottom)
        baseline = height - bottom
        max_cycles = max(1, max(int(item.get("cycles", 0)) for item in self._series))
        count = len(self._series)
        slot = plot_width / count
        bar_width = max(6.0, min(26.0, slot * 0.56))

        painter.setPen(QPen(qcolor(theme["border"]), 1.0))
        painter.drawLine(int(left), int(baseline + 0.5), int(width - right), int(baseline + 0.5))

        if max_cycles <= 1 and all(int(item.get("cycles", 0)) == 0 for item in self._series):
            painter.setPen(qcolor(theme["muted"]))
            empty_font = QFont(self.font())
            empty_font.setPointSizeF(10.0)
            painter.setFont(empty_font)
            painter.drawText(
                QRectF(left, top, plot_width, plot_height * 0.65),
                Qt.AlignmentFlag.AlignCenter,
                "No cycles recorded yet.\nStart a macro to see activity here.",
            )

        label_font = QFont(self.font())
        label_font.setPointSizeF(8.0)
        value_font = QFont(self.font())
        value_font.setPointSizeF(8.0)
        value_font.setWeight(QFont.Weight.Bold)
        today_key = date.today().isoformat()

        for index, item in enumerate(self._series):
            cycles = max(0, int(item.get("cycles", 0)))
            day = str(item.get("date", ""))
            is_today = day == today_key
            x = left + slot * index + (slot - bar_width) / 2.0
            bar_height = (cycles / max_cycles) * (plot_height - 6.0) if cycles > 0 else 0.0
            if bar_height > 0:
                bar_height = max(3.0, bar_height)
                rect = QRectF(x, baseline - bar_height, bar_width, bar_height)
                path = QPainterPath()
                path.addRoundedRect(rect, min(5.0, bar_width / 2.0), min(5.0, bar_width / 2.0))
                gradient = QLinearGradient(rect.topLeft(), rect.bottomLeft())
                top_color = qcolor(theme["accent_bright"], 245 if is_today else 190)
                bottom_color = qcolor(theme["accent"], 200 if is_today else 120)
                gradient.setColorAt(0.0, top_color)
                gradient.setColorAt(1.0, bottom_color)
                painter.fillPath(path, gradient)
                if cycles > 0:
                    painter.setFont(value_font)
                    painter.setPen(qcolor(theme["accent_bright"] if is_today else theme["text_soft"]))
                    painter.drawText(
                        QRectF(x - 8, baseline - bar_height - 17, bar_width + 16, 15),
                        Qt.AlignmentFlag.AlignHCenter | Qt.AlignRight | Qt.AlignmentFlag.AlignBottom,
                        str(cycles),
                    )

            painter.setFont(label_font)
            painter.setPen(qcolor(theme["accent_bright"]) if is_today else theme["muted"]))
            try:
                day_number = str(int(day[8:10]))
            except Exception:
                day_number = "?"
            painter.drawText(
                QRectF(x - 8, baseline + 5, bar_width + 16, 15),
                Qt.AlignmentFlag.AlignHCenter | Qt.AlignRight | Qt.AlignmentFlag.AlignTop,
                day_number,
            )
        painter.end()


class StatsPage(BasePage):
    """Lifetime and daily statistics stored by :class:`StatsStore`."""

    def __init__(self, main: Any) -> None:
        super().__init__(main)
        root = QVBoxLayout(self)
        root.setContentsMargins(0, 0, 4, 8)
        root.setSpacing(14)

        metrics = QHBoxLayout()
        metrics.setSpacing(14)
        self.card_total = MetricCard("Total cycles", "0", "All recorded automation cycles")
        self.card_today = MetricCard("Today", "0", "0 sessions today")
        self.card_sessions = MetricCard("Sessions", "0", "Macro runs recorded")
        self.card_runtime = MetricCard("Total runtime", "0s", "Active time without pauses")
        for card in (self.card_total, self.card_today, self.card_sessions, self.card_runtime):
            metrics.addWidget(card, 1)
        root.addLayout(metrics)

        middle = QHBoxLayout()
        middle.setSpacing(14)

        macro_card = GlassCard(padding=18)
        macro_head = QHBoxLayout()
        macro_head.setContentsMargins(0, 0, 0, 0)
        macro_title = QLabel("Cycles by Macro")
        macro_title.setObjectName("h2")
        macro_head.addWidget(macro_title)
        macro_head.addStretch(1)
        self.macro_chip = QLabel("0 MACROS")
        self.macro_chip.setObjectName("hintChip")
        macro_head.addWidget(self.macro_chip)
        macro_card.body.addLayout(macro_head)
        self.macro_table = QTableWidget(0, 4)
        self.macro_table.setHorizontalHeaderLabels(["MACRO", "CYCLES", "RUNTIME", "SHARE"])
        self._configure_table(self.macro_table)
        header = self.macro_table.horizontalHeader()
        header.setSectionResizeMode(0, QHeaderView.ResizeMode.Stretch)
        for column in (1, 2, 3):
            header.setSectionResizeMode(column, QHeaderView.ResizeMode.ResizeToContents)
        self.macro_table.setMinimumHeight(186)
        macro_card.body.addWidget(self.macro_table, 1)
        middle.addWidget(macro_card, 11)

        chart_card = GlassCard(padding=18)
        chart_head = QHBoxLayout()
        chart_head.setContentsMargins(0, 0, 0, 0)
        chart_title = QLabel("Last 14 Days")
        chart_title.setObjectName("h2")
        chart_head.addWidget(chart_title)
        chart_head.addStretch(1)
        chart_chip = QLabel("CYCLES PER DAY")
        chart_chip.setObjectName("hintChip")
        chart_head.addWidget(chart_chip)
        chart_card.body.addLayout(chart_head)
        self.chart = DailyBarChart()
        chart_card.body.addWidget(self.chart, 1)
        chart_card.body.addWidget(hint_label("The right-most bar is today. Dates are shown as the day of the month."))
        middle.addWidget(chart_card, 9)
        root.addLayout(middle)

        recent_card = GlassCard(padding=18)
        recent_head = QHBoxLayout()
        recent_head.setContentsMargins(0, 0, 0, 0)
        recent_title = QLabel("Recent Sessions")
        recent_title.setObjectName("h2")
        recent_head.addWidget(recent_title)
        recent_head.addStretch(1)
        refresh_btn = make_button("Refresh", "ghost", small=True)
        refresh_btn.clicked.connect(self.refresh)
        self.reset_btn = make_button("Reset Statistics", "danger", small=True)
        self.reset_btn.clicked.connect(self._on_reset)
        recent_head.addWidget(refresh_btn)
        recent_head.addWidget(self.reset_btn)
        recent_card.body.addLayout(recent_head)
        self.sessions_table = QTableWidget(0, 5)
        self.sessions_table.setHorizontalHeaderLabels(["STARTED", "MACRO", "CYCLES", "DURATION", "STATUS"])
        self._configure_table(self.sessions_table)
        session_header = self.sessions_table.horizontalHeader()
        session_header.setSectionResizeMode(0, QHeaderView.ResizeMode.ResizeToContents)
        session_header.setSectionResizeMode(1, QHeaderView.ResizeMode.Stretch)
        for column in (2, 3):
            session_header.setSectionResizeMode(column, QHeaderView.ResizeMode.ResizeToContents)
        session_header.setSectionResizeMode(4, QHeaderView.ResizeMode.Stretch)
        self.sessions_table.setMinimumHeight(170)
        recent_card.body.addWidget(self.sessions_table, 1)
        root.addWidget(recent_card, 1)

    @staticmethod
    def _configure_table(table: QTableWidget) -> None:
        table.setEditTriggers(QAbstractItemView.EditTrigger.NoEditTriggers)
        table.setSelectionBehavior(QAbstractItemView.SelectionBehavior.SelectRows)
        table.setSelectionMode(QAbstractItemView.SelectionMode.SingleSelection)
        table.setFocusPolicy(Qt.FocusPolicy.NoFocus)
        table.verticalHeader().setVisible(False)
        table.verticalHeader().setDefaultSectionSize(32)
        table.setShowGrid(False)
        table.setAlternatingRowColors(False)
        table.horizontalHeader().setHighlightSections(False)
        table.horizontalHeader().setDefaultAlignment(Qt.AlignmentFlag.AlignLeft | Qt.AlignmentFlag.AlignVCenter)

    def showEvent(self, event) -> None:  # noqa: N802
        super().showEvent(event)
        self.on_show()

    def on_show(self) -> None:
        self.refresh()

    @staticmethod
    def _cell(text: str, align: Qt.AlignmentFlag = Qt.AlignmentFlag.AlignLeft | Qt.AlignRight | Qt.AlignmentFlag.AlignVCenter) -> QTableWidgetItem:
        item = QTableWidgetItem(text)
        item.setFlags(Qt.ItemFlag.ItemMsEnabled | Qt.ItemFlag.ItemIsSelectable)
        item.setTextAlignment(align)
        return item

    def refresh(self) -> None:
        snapshot = self.controller.stats.snapshot(14)
        total_cycles = int(snapshot["total_cycles"])
        today = snapshot["today"]
        self.card_total.set_value(f"{total_cycles:,}", "All recorded automation cycles")
        self.card_today.set_value(f"{int(today['cycles']):,}", f"{int(today['sessions'])} session{'s} if int(today['sessions']) != 1 else ''} today · {format_runtime(today['runtime_seconds'])}")
        self.card_sessions.set_value(f"{int(snapshot['total_sessions']):,}", "Macro runs recorded")
        self.card_runtime.set_value(format_runtime(snapshot["total_runtime_seconds"], "Active time without pauses")
        self.reset_btn.setEnabled(total_cycles > 0 or int(snapshot["total_sessions"]) > 0)

        rows = snapshot["macro_rows"]
        self.macro_table.setRowCount(len(rows))
        for row, entry in enumerate(rows):
            cycles = int(entry.get("cycles", 0))
            share = (cycles / total_cycles * 100.0) if total_cycles else 0.0
            self.macro_table.setItem(row, 0, self._cell(str(entry.get("name", "Macro"))))
            self.macro_table.setItem(row, 1, self._cell(f"{cycles:,}", Qt.AlignmentFlag.AlignRight | Qt.AlignRight | Qt.AlignmentFlag.AlignVCenter))
            self.macro_table.setItem(row, 2, self._cell(format_runtime(entry.get("runtime_seconds", 0.0)), Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter))
            self.macro_table.setItem(row, 3, self._cell(f"{share:.1f}%", Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter))
            self.macro_chip.setText(f"{len(rows)} MACROz'S' if len(rows) != 1 else ''}")

        self.chart.set_data(snapshot["daily_series"])

        sessions = snapshot["recent_sessions"][:25]
        self._session_count = len(sessions)
        self.sessions_table.setRowCount(len(sessions))
        theme = colors()
        for row, entry in enumerate(sessions):
            status = str(entry.get("status", ""))
            self.sessions_table.setItem(row, 0, self._cell(format_local_datetime(entry.get("started_at"))))
            self.sessions_table.setItem(row, 1, self._cell(truncate(str(entry.get("macro_name", "Macro")), 46)))
            self.sessions_table.setItem(row, 2, self._cell(f"{int(entry.get('cycles', 0)):!}", Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter))
            self.sessions_table.setItem(row, 3, self._cell(format_clock(entry.get("duration_seconds", 0.0))), Qt.AlignmentFlag.AlignRight | Qt.AlignmentFlag.AlignVCenter))
            status_item = self._cell(truncate(status, 44))
            lowered = status.lower()
            if lowered.startswith("error") or lowered.startswith("emergency"):
                status_item.setForeground(QColor(theme["danger"]))
            elif lowered.startswith("completed"):
                status_item.setForeground(QColor(theme["success"]))
            elif lowered.startswith("stopped") or lowered.startswith("paused"):
                status_item.setForeground(QColor(theme["warning"]))
            status_item.setToolTip(status)
            self.sessions_table.setItem(row, 4, status_item)

    def _on_reset(self) -> None:
        answer = QMessageBox.question(
            self,
            "Reset statistics?",
            "Delete all recorded cycles, sessions and history?\n\nSettings, macros and templates are not changed. This cannot be undone.",
            QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
            QMessageBox.StandardButton.No,
        )
        if answer != QMessageBox.StandardButton.Yes:
            return
        try:
            self.controller.stats.reset()
        except Exception as exc:
            QMessageBox.warning(self, "Could not reset statistics", str(exc))
            return
        self.main.log_event("Statistics reset.", "warning")
        self.refresh()

    def apply_engine_state(self, state: str) -> None:
        if state == "stopped" and self.isVisible():
            self.refresh()
