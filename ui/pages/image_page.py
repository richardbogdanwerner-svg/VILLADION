"""Image Recognition page: template library, defaults and live OpenCV test."""

from __future__ import annotations

import copy
import time
from typing import Any

from PySide6.QtCore import QThread, QTimer, Qt, Signal
from PySide6.QtGui import QColor, QImage, QPainter, QPen, QPixmap
from PySide6.QtWidgets import (
    QComboBox,
    QHBoxLayout,
    QLabel,
    QListWidget,
    QMessageBox,
    QSizePolicy,
    QSlider,
    QVBoxLayout,
    QWidget,
)

from image_detection.detector import ImageDetector, Match
from ui.dialogs import import_template_interactive, style_combo
from ui.pages.base import BasePage
from ui.theme import colors
from ui.widgets import (
    GlassCard,
    ToggleSwitch,
    caps_label,
    field_label,
    hint_label,
    make_button,
    number_spin,
    repolish,
)

_PREVIEW_STYLE = (
    "background: rgba(3, 9, 18, 0.60); border: 1px solid rgba(135, 175, 220, 0.16); border-radius: 10px;"
)


class DetectionTestThread(QThread):
    """Capture and match screens until the template is found or time runs out."""

    result = Signal(object)

    def __init__(
        self,
        detector: ImageDetector,
        template: str,
        threshold: float,
        timeout: float,
        poll_seconds: float,
        show_preview: bool,
        parent: QWidget | None = None,
    ) -> None:
        super().__init__(parent)
        self._detector = detector
        self._template = template
        self._threshold = threshold
        self._timeout = max(0.0, timeout)
        self._poll_seconds = max(0.05, poll_seconds)
        self._show_preview = show_preview
        self.preview_enabled = True

    def run(self) -> None:  # noqa: D401
        deadline = time.monotonic() + self._timeout
        last: Match | None = None
        screen = None
        error: str | None = None
        while True:
            if self.isInterruptionRequested():
                break
            try:
                screen = self._detector.capture_screen_rgb()
                last = self._detector.find(self._template, self._threshold, screen_rgb=screen)
            except Exception as exc:
                error = str(exc)
                screen = None
                break
            if last.found:
                break
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                break
            self.msleep(int(max(50.0, min(self._poll_seconds, remaining) * 1000.0)))
        cancelled = self.isInterruptionRequested()
        self.result.emit(
            {
                "match": last,
                "screen": screen if (self._show_preview and not cancelled and error is None) else None,
                "error": error,
                "cancelled": cancelled,
            }
        )


class ImagePage(BasePage):
    """Manage template images and test detection without blocking the UI."""

    def __init__(self, main: Any) -> None:
        super().__init__(main)
        self._thread: DetectionTestThread | None = None
        self._pending_start = False
        self._refreshing = False

        root = QVBoxLayout(self)
        root.setContentsMargins(0, 0, 4, 8)
        root.setSpacing(14)

        top = QHBoxLayout()
        top.setSpacing(14)

        # ============================================================ template library
        library = GlassCard(padding=18)
        lib_head = QHBoxLayout()
        lib_head.setContentsMargins(0, 0, 0, 0)
        lib_title = QLabel("Template Library")
        lib_title.setObjectName("h2")
        lib_head.addWidget(lib_title)
        lib_head.addStretch(1)
        self.template_count = QLabel("0 TEMPLATES")
        self.template_count.setObjectName("hintChip")
        lib_head.addWidget(self.template_count)
        library.body.addLayout(lib_head)

        lib_body = QHBoxLayout()
        lib_body.setSpacing(12)
        self.template_list = QListWidget()
        self.template_list.setMinimumHeight(176)
        self.template_list.setMaximumHeight(210)
        self.template_list.currentItemChanged.connect(self._on_template_selected)
        lib_body.addWidget(self.template_list, 1)

        preview_col = QVBoxLayout()
        preview_col.setSpacing(6)
        self.template_preview = QLabel("Select a template")
        self.template_preview.setObjectName("muted")
        self.template_preview.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self.template_preview.setFixedSize(148, 108)
        self.template_preview.setStyleSheet(_PREVIEW_STYLE + " color: #8397b0; font-size: 11px;")
        preview_col.addWidget(self.template_preview)
        self.template_meta = QLabel("No template selected")
        self.template_meta.setObjectName("fieldHint")
        self.template_meta.setWordWrap(True)
        self.template_meta.setMaximumWidth(150)
        preview_col.addWidget(self.template_meta)
        preview_col.addStretch(1)
        lib_body.addLayout(preview_col)
        library.body.addLayout(lib_body)

        lib_buttons = QHBoxLayout()
        lib_buttons.setSpacing(8)
        import_btn = make_button("Import Image", "primary", small=True)
        import_btn.clicked.connect(self._on_import)
        self.remove_button = make_button("Remove", "danger", small=True)
        self.remove_button.clicked.connect(self._on_remove)
        refresh_btn = make_button("Refresh", "ghost", small=True)
        refresh_btn.clicked.connect(lambda: self.refresh_templates())
        lib_buttons.addWidget(import_btn)
        lib_buttons.addWidget(self.remove_button)
        lib_buttons.addWidget(refresh_btn)
        lib_buttons.addStretch(1)
        library.body.addLayout(lib_buttons)
        library.body.addWidget(
            hint_label("Use a small, clear crop of the element to find, such as a bite alert or a button. PNG images without transparency work best.")
        )
        top.addWidget(library, 11)

        # ============================================================ defaults
        defaults_card = GlassCard(padding=18)
        def_head = QHBoxLayout()
        def_head.setContentsMargins(0, 0, 0, 0)
        def_title = QLabel("Detection Defaults")
        def_title.setObjectName("h2")
        def_head.addWidget(def_title)
        def_head.addStretch(1)
        def_chip = QLabel("OPENCV")
        def_chip.setObjectName("hintChip")
        def_head.addWidget(def_chip)
        defaults_card.body.addLayout(def_head)
        defaults_card.body.addWidget(
            hint_label("These values are used by live tests and as the starting values for new Image condition actions. Each action stores its own threshold and timeout.")
        )

        threshold_row = QHBoxLayout()
        threshold_row.setSpacing(10)
        threshold_row.addWidget(field_label("Confidence threshold"))
        threshold_row.addStretch(1)
        self.threshold_value = QLabel("82%")
        self.threshold_value.setObjectName("monoValue")
        threshold_row.addWidget(self.threshold_value)
        defaults_card.body.addLayout(threshold_row)
        self.threshold_slider = QSlider(Qt.Orientation.Horizontal)
        self.threshold_slider.setRange(30, 99)
        self.threshold_slider.setSingleStep(1)
        self.threshold_slider.setPageStep(5)
        self.threshold_slider.valueChanged.connect(self._on_threshold_changed)
        defaults_card.body.addWidget(self.threshold_slider)
        self.threshold_hint = hint_label("Lower finds more matches but can add false positives. 0.80–0.90 is a good start.")
        defaults_card.body.addWidget(self.threshold_hint)

        number_row = QHBoxLayout()
        number_row.setSpacing(12)
        timeout_col = QVBoxLayout()
        timeout_col.setSpacing(4)
        timeout_col.addWidget(field_label("Detection timeout"))
        self.timeout_spin = number_spin(0.0, 120.0, 5.0, step=0.5, decimals=1, suffix=" s", minimum_width=110)
        timeout_col.addWidget(self.timeout_spin)
        number_row.addLayout(timeout_col)
        poll_col = QVBoxLayout()
        poll_col.setSpacing(4)
        poll_col.addWidget(field_label("Test poll interval"))
        self.poll_spin = number_spin(50, 2000, 250, step=50, decimals=0, suffix=" ms", minimum_width=110)
        poll_col.addWidget(self.poll_spin)
        number_row.addLayout(poll_col)
        number_row.addStretch(1)
        defaults_card.body.addLayout(number_row)

        preview_row = QHBoxLayout()
        preview_row.setSpacing(10)
        self.preview_toggle = ToggleSwitch()
        self.preview_toggle.setAccessibleName("Show screenshot preview after a test")
        preview_row.addWidget(self.preview_toggle)
        preview_text = QVBoxLayout()
        preview_text.setSpacing(1)
        preview_text.addWidget(field_label("Show screenshot preview after a test"))
        preview_text.addWidget(hint_label("Off: the test only reports the result. No screenshot is kept."))
        preview_row.addLayout(preview_text, 1)
        defaults_card.body.addLayout(preview_row)

        save_row = QHBoxLayout()
        save_btn = make_button("Save Settings", "primary")
        save_btn.clicked.connect(self._on_save_settings)
        self.save_status = QLabel("")
        self.save_status.setObjectName("fieldHint")
        save_row.addWidget(save_btn)
        save_row.addWidget(self.save_status, 1)
        defaults_card.body.addLayout(save_row)
        defaults_card.body.addWidget(
            hint_label("Templates are matched against the whole current screen. No fixed coordinates are stored.")
        )
        top.addWidget(defaults_card, 10)
        root.addLayout(top)

        # ============================================================ live test
        test_card = GlassCard(padding=18)
        test_head = QHBoxLayout()
        test_head.setContentsMargins(0, 0, 0, 0)
        test_title = QLabel("Live Test")
        test_title.setObjectName("h2")
        test_head.addWidget(test_title)
        test_head.addStretch(1)
        self.test_template_label = QLabel("NO TEMPLATE")
        self.test_template_label.setObjectName("hintChip")
        test_head.addWidget(self.test_template_label)
        test_card.body.addLayout(test_head)

        controls = QHBoxLayout()
        controls.setSpacing(10)
        controls.addWidget(field_label("Template"))
        self.test_combo = style_combo(QComboBox())
        self.test_combo.setMinimumWidth(200)
        controls.addWidget(self.test_combo, 1)
        self.test_button = make_button("Test Detection", "primary")
        self.test_button.clicked.connect(self._on_test_clicked)
        controls.addWidget(self.test_button)
        self.cancel_button = make_button("Cancel", "ghost")
        self.cancel_button.setEnabled(False)
        self.cancel_button.clicked.connect(self._on_cancel_clicked)
        controls.addWidget(self.cancel_button)
        controls.addStretch(1)
        test_card.body.addLayout(controls)

        self.test_status = QLabel("Choose a template and press Test Detection.")
        self.test_status.setObjectName("fieldHint")
        self.test_status.setWordWrap(True)
        test_card.body.addWidget(self.test_status)

        self.test_preview = QLabel("")
        self.test_preview.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self.test_preview.setMinimumHeight(220)
        self.test_preview.setMaximumHeight(280)
        self.test_preview.setSizePolicy(QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Fixed)
        self.test_preview.setStyleSheet(_PREVIEW_STYLE)
        self.test_preview.hide()
        test_card.body.addWidget(self.test_preview)

        test_card.body.addWidget(
            hint_label("A test waits 1 second before it captures the screen, so you can switch to the game window. It then checks again at each poll interval until the template is found or the timeout ends.")
        )
        root.addWidget(test_card)
        root.addStretch(1)

        self._start_timer = QTimer(self)
        self._start_timer.setSingleShot(True)
        self._start_timer.setInterval(1000)
        self._start_timer.timeout.connect(self._launch_test)

        self.load_from_settings()
        self.refresh_templates()
        self._update_test_controls()

    # ------------------------------------------------------------------ lifecycle
    def showEvent(self, event) -> None:  # noqa: N802
        super().showEvent(event)
        self.on_show()

    def hideEvent(self, event) -> None:  # noqa: N802
        self.cancel_test(silent=True)
        super().hideEvent(event)

    def on_show(self) -> None:
        self.load_from_settings()
        self.refresh_templates()
        self._update_test_controls()

    def shutdown(self) -> None:
        """Stop a running test before the application closes."""
        self.cancel_test(silent=True)
        thread = self._thread
        if thread is not None and thread.isRunning():
            thread.requestInterruption()
            thread.wait(1500)

    # ------------------------------------------------------------------ settings
    def load_from_settings(self) -> None:
        config = self.cfg.settings["image_detection"]
        self.threshold_slider.blockSignals(True)
        self.threshold_slider.setValue(int(round(float(config["threshold"]) * 100)))
        self.threshold_slider.blockSignals(False)
        self._on_threshold_changed(self.threshold_slider.value())
        self.timeout_spin.setValue(float(config["timeout_seconds"]))
        self.poll_spin.setValue(int(config["test_poll_interval_ms"]))
        self.preview_toggle.set_value(bool(config["show_preview"]))
        self.save_status.setText("")

    def _on_threshold_changed(self, value: int) -> None:
        self.threshold_value.setText(f"{value}%")
        self.threshold_value.setToolTip("OpenCV correlation confidence (0.30–0.99).")

    def _on_save_settings(self) -> None:
        new_settings = copy.deepcopy(self.cfg.settings)
        new_settings["image_detection"] = {
            "threshold": round(self.threshold_slider.value() / 100.0, 2),
            "timeout_seconds": round(float(self.timeout_spin.value()), 3),
            "show_preview": bool(self.preview_toggle.value()),
            "test_poll_interval_ms": int(self.poll_spin.value()),
        }
        try:
            self.cfg.save_settings(new_settings)
        except Exception as exc:
            QMessageBox.warning(self, "Could not save settings", f"Could not save detection defaults: {exc}")
            return
        self.save_status.setText("Detection defaults saved.")
        self.main.log_event("Image detection defaults saved.", "info")

    # ------------------------------------------------------------------ templates
    def _selected_template(self) -> str | None:
        item = self.template_list.currentItem()
        if item is None:
            return None
        return item.text() or None

    def refresh_templates(self, select: str | None = None) -> None:
        detector = self.controller.detector
        wanted = select or self._selected_template() or self.test_combo.currentData()
        names = detector.list_templates()
        self._refreshing = True
        self.template_list.clear()
        for name in names:
            self.template_list.addItem(name)
        row = names.index(wanted) if wanted in names else (0 if names else -1)
        self.template_list.setCurrentRow(row)
        self._refreshing = False

        test_wanted = self.test_combo.currentData()
        self.test_combo.blockSignals(True)
        self.test_combo.clear()
        if names:
            for name in names:
                self.test_combo.addItem(name, name)
            index = self.test_combo.findData(test_wanted)
            self.test_combo.setCurrentIndex(index if index >= 0 else 0)
        else:
            self.test_combo.addItem("No templates yet — import an image", "")
        self.test_combo.blockSignals(False)

        self.template_count.setText(f"{len(names)} TEMPLATE{'S' if len(names) != 1 else ''}")
        self._on_template_selected()
        self._update_test_controls()

    def _on_template_selected(self, *args: Any) -> None:
        if self._refreshing:
            return
        name = self._selected_template()
        if name is None:
            self.template_preview.setPixmap(QPixmap())
            self.template_preview.setText("Select a template")
            self.template_meta.setText("No template selected")
            self.remove_button.setEnabled(False)
            return
        path = self.controller.detector.templates_dir / name
        pixmap = QPixmap(str(path))
        if pixmap.isNull():
            self.template_preview.setPixmap(QPixmap())
            self.template_preview.setText("Unreadable image")
        else:
            self.template_preview.setText("")
            self.template_preview.setPixmap(
                pixmap.scaled(140, 100, Qt.AspectRatioMode.KeepAspectRatio, Qt.TransformationMode.SmoothTransformation)
            )
        try:
            size_kb = path.stat().st_size / 1024.0
        except OSError:
            size_kb = 0.0
        dimensions = self.controller.detector.template_size(name)
        size_text = f"{dimensions[0]} × {dimensions[1]} px" if dimensions else "Unknown size"
        self.template_meta.setText(f"{name}\n{size_text}\n{size_kb:.1f} KB")
        self.remove_button.setEnabled(True)

    def _on_import(self) -> None:
        name = import_template_interactive(self, self.controller.detector)
        if not name:
            return
        self.refresh_templates(select=name)
        self.test_combo.setCurrentIndex(max(0, self.test_combo.findData(name)))
        self.main.log_event(f"Template imported: {name}", "info")

    def _on_remove(self) -> None:
        name = self._selected_template()
        if not name:
            return
        answer = QMessageBox.question(
            self,
            "Remove template?",
            f"Remove '{name}' from the template library?\n\nMacros or image conditions that use this template stop with an error until you add it again.",
            QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
            QMessageBox.StandardButton.No,
        )
        if answer != QMessageBox.StandardButton.Yes:
            return
        try:
            self.controller.detector.remove_template(name)
        except Exception as exc:
            QMessageBox.warning(self, "Could not remove template", str(exc))
            return
        self.main.log_event(f"Template removed: {name}", "info")
        self.refresh_templates()

    # ------------------------------------------------------------------ live test
    def _update_test_controls(self) -> None:
        template = self.test_combo.currentData() or ""
        self.test_template_label.setText(template.upper() if template else "NO TEMPLATE")
        has_template = bool(template)
        busy = self._pending_start or (self._thread is not None and self._thread.isRunning())
        self.test_button.setEnabled(has_template and not busy)
        self.cancel_button.setEnabled(busy)

    def _set_test_status(self, text: str, kind: str = "muted") -> None:
        self.test_status.setText(text)
        object_name = {
            "ok": "statusOk",
            "error": "statusError",
            "warn": "statusWarn",
        }.get(kind, "fieldHint")
        if self.test_status.objectName() != object_name:
            self.test_status.setObjectName(object_name)
            repolish(self.test_status)

    def _on_test_clicked(self) -> None:
        template = self.test_combo.currentData() or ""
        if not template:
            self._set_test_status("Import a template image first.", "warn")
            return
        if self._pending_start or (self._thread is not None and self._thread.isRunning()):
            return
        self._pending_start = True
        self.test_preview.hide()
        self._set_test_status("Starting in 1 s — switch to the window that contains the element.", "muted")
        self._update_test_controls()
        self._start_timer.start()

    def _on_cancel_clicked(self) -> None:
        if self._pending_start:
            self._start_timer.stop()
            self._pending_start = False
            self._set_test_status("Test cancelled.", "muted")
            self._update_test_controls()
            return
        thread = self._thread
        if thread is not None and thread.isRunning():
            thread.requestInterruption()
            self.cancel_button.setEnabled(False)
            self._set_test_status("Cancelling test…", "muted")

    def cancel_test(self, *, silent: bool = False) -> None:
        if self._pending_start:
            self._start_timer.stop()
            self._pending_start = False
            if not silent:
                self._set_test_status("Test cancelled.", "muted")
        thread = self._thread
        if thread is not None and thread.isRunning():
            thread.requestInterruption()
        self._update_test_controls()

    def _launch_test(self) -> None:
        self._pending_start = False
        template = self.test_combo.currentData() or ""
        if not template or not self.isVisible():
            self._update_test_controls()
            return
        process = DetectionTestThread(
            detector=self.controller.detector,
            template=template,
            threshold=self.threshold_slider.value() / 100.0,
            timeout=float(self.timeout_spin.value()),
            poll_seconds=int(self.poll_spin.value()) / 1000.0,
            show_preview=bool(self.preview_toggle.value()),
            parent=self,
        )
        process.preview_enabled = bool(self.preview_toggle.value())
        self._thread = process
        process.result.connect(self._on_test_result)
        process.finished.connect(self._on_thread_finished)
        self._set_test_status(
            f"Checking for '{template}' (threshold {self.threshold_slider.value() / 100.0:.2f}, timeout {float(self.timeout_spin.value()):g} s)…",
            "muted",
        )
        self.cancel_button.setEnabled(True)
        self.test_button.setEnabled(False)
        process.start()

    def _on_test_result(self, payload: dict[str, Any]) -> None:
        match: Match | None = payload.get("match")
        screen = payload.get("screen")
        error = payload.get("error")
        cancelled = bool(payload.get("cancelled"))
        template = self.test_combo.currentData() or "template"
        timeout = float(self.timeout_spin.value())

        if cancelled:
            self._set_test_status("Test cancelled.", "muted")
            self.test_preview.hide()
            return
        if error:
            self._set_test_status(f"Test failed: {error}", "error")
            self.test_preview.hide()
            return
        if match is not None and match.found:
            cx, cy = match.center
            width = int(screen.shape[1]) if screen is not None else 0
            height = int(screen.shape[0]) if screen is not None else 0
            location = f" at ({cx}, {cy})" if width and height else ""
            self._set_test_status(
                f"Match found: {match.score_percent}% confidence (threshold {self.threshold_slider.value()}%){location}. Template: '{template}'.",
                "ok",
            )
            if screen is not None:
                self._render_preview(screen, match)
            else:
                self.test_preview.hide()
            return

        best = f" Best confidence: {match.score_percent}%." if match is not None else ""
        self._set_test_status(
            f"Not found within {timeout:g} s. Raise the threshold or add a clearer template.{best}",
            "warn",
        )
        if screen is not None:
            self._render_preview(screen, None)
        else:
            self.test_preview.hide()

    def _on_thread_finished(self) -> None:
        thread = self.sender()
        if thread is self._thread:
            self._thread = None
        if isinstance(thread, QThread):
            thread.deleteLater()
        self._update_test_controls()

    def _render_preview(self, screen: Any, match: Match | None) -> None:
        try:
            height, width = int(screen.shape[0]), int(screen.shape[1])
            image = QImage(screen.tobytes(), width, height, width * 3, QImage.Format.Format_RGB888).copy()
            if match is not None and match.found:
                painter = QPainter(image)
                painter.setRenderHint(QPainter.RenderHint.Antialiasing, True)
                accent = QColor(colors()["accent"])
                pen_width = max(3, int(round(min(width, height) / 240)))
                painter.setPen(QPen(accent, pen_width))
                painter.setBrush(Qt.BrushStyle.NoBrush)
                painter.drawRect(match.x, match.y, match.width, match.height)
                label = f"{match.score_percent}%"
                font = painter.font()
                font.setPointSize(max(9, int(round(min(width, height) / 70))))
                font.setBold(True)
                painter.setFont(font)
                badge_width = painter.fontMetrics().horizontalAdvance(label) + 16
                badge_height = painter.fontMetrics().height() + 8
                bx = max(0, min(width - badge_width, match.x))
                by = max(0, match.y - badge_height - 2)
                painter.fillRect(bx, by, badge_width, badge_height, QColor(4, 18, 30, 225))
                painter.setPen(accent)
                painter.drawText(bx + 8, by + badge_height - 5, label)
                painter.end()
            pixmap = QPixmap.fromImage(image)
            available_width = max(520, self.test_preview.width() - 12 if self.test_preview.width() > 100 else 720)
            available_height = 252
            scaled = pixmap.scaled(
                available_width,
                available_height,
                Qt.AspectRatioMode.KeepAspectRatio,
                Qt.TransformationMode.SmoothTransformation,
            )
            self.test_preview.setPixmap(scaled)
            self.test_preview.show()
        except Exception as exc:
            self.test_preview.hide()
            self.main.log_event(f"Could not render the screenshot preview: {exc}", "warning")
