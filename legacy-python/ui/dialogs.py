"""Dialogs and small shared UI actions."""

from __future__ import annotations

import copy
from typing import Any, Callable

from PySide6.QtCore import Qt
from PySide6.QtWidgets import (
    QComboBox,
    QDialog,
    QFileDialog,
    QFrame,
    QGridLayout,
    QHBoxLayout,
    QLabel,
    QMessageBox,
    QPushButton,
    QStackedWidget,
    QVBoxLayout,
    QWidget,
)

from image_detection.detector import ImageDetectionError
from macro_engine.errors import MacroValidationError
from macro_engine.models import ACTION_TYPE_LABELS, ACTION_TYPES, normalize_action
from ui.widgets import field_label, hint_label, line_edit, make_button, number_spin

_SUPPORTED_IMAGE_FILTER = "Images (*.png *.jpg *.jpeg *.bmp *.webp)"


def style_combo(combo: QComboBox) -> QComboBox:
    combo.setMinimumHeight(34)
    combo.setCursor(Qt.CursorShape.PointingHandCursor)
    return combo


def import_template_interactive(parent: QWidget | None, detector: Any) -> str | None:
    """Ask for an image file and copy it into the template library."""
    path, _ = QFileDialog.getOpenFileName(parent, "Import template image", "", _SUPPORTED_IMAGE_FILTER)
    if not path:
        return None
    from pathlib import Path

    try:
        name = detector.import_template(path)
    except FileExistsError:
        answer = QMessageBox.question(
            parent,
            "Replace template?",
            f"A template named '{Path(path).name}' already exists. Replace it?",
            QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
            QMessageBox.StandardButton.No,
        )
        if answer != QMessageBox.StandardButton.Yes:
            return None
        try:
            name = detector.import_template(path, overwrite=True)
        except Exception as exc:
            QMessageBox.warning(parent, "Import failed", str(exc))
            return None
    except ImageDetectionError as exc:
        QMessageBox.warning(parent, "Import failed", str(exc))
        return None
    except Exception as exc:
        QMessageBox.warning(parent, "Import failed", f"Could not import the image: {exc}")
        return None
    return name


class ActionDialog(QDialog):
    """Create or edit one macro action."""

    def __init__(
        self,
        parent: QWidget | None,
        *,
        action: dict[str, Any] | None = None,
        templates_provider: Callable[[], list[str]] | None = None,
        import_callback: Callable[[], str | None] | None = None,
        defaults: dict[str, Any] | None = None,
        is_last: bool = True,
        next_type: str | None = None,
    ) -> None:
        super().__init__(parent)
        self._editing = action is not None
        self._is_last = is_last
        self._next_type = next_type
        self._templates_provider = templates_provider or (lambda: [])
        self._import_callback = import_callback
        self._defaults = defaults or {}
        self._result: dict[str, Any] | None = None

        self.setWindowTitle("Edit Action" if self._editing else "Add Action")
        self.setModal(True)
        self.setMinimumWidth(520)

        root = QVBoxLayout(self)
        root.setContentsMargins(24, 22, 24, 20)
        root.setSpacing(14)

        title = QLabel("Edit action" if self._editing else "Add action")
        title.setObjectName("h2")
        root.addWidget(title)
        subtitle = QLabel("Choose an action type, then set its options. Every action is saved as plain JSON.")
        subtitle.setObjectName("muted")
        subtitle.setWordWrap(True)
        root.addWidget(subtitle)

        type_row = QHBoxLayout()
        type_row.setSpacing(12)
        type_label = field_label("Action type")
        type_label.setMinimumWidth(110)
        type_row.addWidget(type_label)
        self.type_combo = style_combo(QComboBox())
        for action_type in ACTION_TYPES:
            self.type_combo.addItem(ACTION_TYPE_LABELS[action_type], action_type)
        type_row.addWidget(self.type_combo, 1)
        root.addLayout(type_row)

        line = QFrame()
        line.setObjectName("hline")
        line.setFrameShape(QFrame.Shape.NoFrame)
        root.addWidget(line)

        self.stack = QStackedWidget()
        self._stack_index: dict[str, int] = {}
        for action_type in ACTION_TYPES:
            page = self._build_page(action_type)
            self._stack_index[action_type] = self.stack.addWidget(page)
        root.addWidget(self.stack)

        buttons = QHBoxLayout()
        buttons.setSpacing(10)
        buttons.addStretch(1)
        cancel = make_button("Cancel")
        cancel.clicked.connect(self.reject)
        self.save_button = make_button("Save Action", "primary")
        self.save_button.clicked.connect(self._on_accept)
        buttons.addWidget(cancel)
        buttons.addWidget(self.save_button)
        root.addLayout(buttons)

        self.type_combo.currentIndexChanged.connect(self._on_type_changed)
        if action is not None:
            self._load_action(action)
        else:
            self.type_combo.setCurrentIndex(0)
        self._on_type_changed()

    # ------------------------------------------------------------------ pages
    def _build_page(self, action_type: str) -> QWidget:
        page = QWidget()
        layout = QVBoxLayout(page)
        layout.setContentsMargins(0, 2, 0, 2)
        layout.setSpacing(10)

        if action_type == "key":
            row = QHBoxLayout()
            row.setSpacing(12)
            row.addWidget(field_label("Key name"), 1)
            self.key_edit = line_edit("For example: 1, e, space, enter, shift")
            self.key_edit.setMaxLength(24)
            row.addWidget(self.key_edit, 2)
            layout.addLayout(row)
            layout.addWidget(hint_label("Use PyAutoGUI key names: letters, digits, space, enter, esc, tab, shift, ctrl, f1–f12."))

            mode_row = QHBoxLayout()
            mode_row.setSpacing(12)
            mode_label = field_label("Key mode")
            mode_label.setMinimumWidth(74)
            mode_row.addWidget(mode_label)
            self.key_mode_combo = style_combo(QComboBox())
            self.key_mode_combo.addItem("Tap (press and release)", "tap")
            self.key_mode_combo.addItem("Hold for a duration", "hold")
            mode_row.addWidget(self.key_mode_combo, 1)
            layout.addLayout(mode_row)

            self.hold_row = QHBoxLayout()
            self.hold_row.setSpacing(10)
            self.hold_row.addWidget(field_label("Hold time (s)"))
            self.hold_min = number_spin(0.01, 600, 0.8, step=0.1, decimals=2)
            self.hold_max = number_spin(0.01, 600, 1.5, step=0.1, decimals=2)
            self.hold_row.addWidget(QLabel("Min"))
            self.hold_row.addWidget(self.hold_min)
            self.hold_row.addWidget(QLabel("Max"))
            self.hold_row.addWidget(self.hold_max)
            self.hold_row.addStretch(1)
            layout.addLayout(self.hold_row)
            self.key_mode_combo.currentIndexChanged.connect(self._sync_key_mode)
            self.hold_hint = hint_label("A Hold action keeps the key down for a random time between Min and Max. Stop or Pause releases the key immediately.")
            layout.addWidget(self.hold_hint)

        elif action_type == "mouse_click":
            row = QHBoxLayout()
            row.setSpacing(12)
            button_label = field_label("Mouse button")
            button_label.setMinimumWidth(110)
            row.addWidget(button_label)
            self.mouse_button_combo = style_combo(QComboBox())
            for label, value in (("Left", "left"), ("Right", "right"), ("Middle", "middle")):
                self.mouse_button_combo.addItem(label, value)
            row.addWidget(self.mouse_button_combo, 1)
            row.addWidget(field_label("Clicks"))
            self.mouse_clicks = number_spin(1, 5, 1, step=1, decimals=0, minimum_width=76)
            row.addWidget(self.mouse_clicks)
            layout.addLayout(row)
            layout.addWidget(
                hint_label(
                    "The click goes to the current mouse position. Place the cursor before you start, or use an Image condition with "
                    "'Click match' to click a detected element. No fixed coordinates are stored."
                )
            )

        elif action_type == "wait":
            row = QHBoxLayout()
            row.setSpacing(10)
            row.addWidget(field_label("Seconds"))
            self.wait_min = number_spin(0.0, 3600.0, 1.0, step=0.1, decimals=2)
            self.wait_max = number_spin(0.0, 3600.0, 1.0, step=0.1, decimals=2)
            row.addWidget(QLabel("Min"))
            row.addWidget(self.wait_min)
            row.addWidget(QLabel("Max"))
            row.addWidget(self.wait_max)
            row.addStretch(1)
            layout.addLayout(row)
            layout.addWidget(hint_label("Each pass waits a random time between Min and Max. Set Min equal to Max for a fixed delay. Delays freeze while the macro is paused."))

        elif action_type == "repeat":
            row = QHBoxLayout()
            row.setSpacing(12)
            label = field_label("Repeat count")
            label.setMinimumWidth(110)
            row.addWidget(label)
            self.repeat_count = number_spin(1, 10000, 2, step=1, decimals=0, minimum_width=100)
            row.addWidget(self.repeat_count)
            row.addStretch(1)
            layout.addLayout(row)
            layout.addWidget(hint_label("Repeats the action directly below this Repeat. Add the action you want to repeat after this one. Repeat must be followed by a keyboard input, mouse click, wait or stop action."))

        elif action_type == "image_condition":
            tpl_row = QHBoxLayout()
            tpl_row.setSpacing(10)
            tpl_label = field_label("Template")
            tpl_label.setMinimumWidth(90)
            tpl_row.addWidget(tpl_label)
            self.template_combo = style_combo(QComboBox())
            self.template_combo.setMinimumWidth(190)
            tpl_row.addWidget(self.template_combo, 1)
            self.import_button = make_button("Import image…", small=True)
            self.import_button.clicked.connect(self._on_import_template)
            tpl_row.addWidget(self.import_button)
            layout.addLayout(tpl_row)
            self._refresh_templates()

            thresholds = self._defaults.get("image_detection", {})
            grid = QGridLayout()
            grid.setHorizontalSpacing(10)
            grid.setVerticalSpacing(8)
            grid.addWidget(field_label("Confidence threshold"), 0, 0)
            self.threshold_spin = number_spin(0.30, 0.99, float(thresholds.get("threshold", 0.82)), step=0.01, decimals=2, minimum_width=86)
            grid.addWidget(self.threshold_spin, 0, 1)
            grid.addWidget(field_label("Timeout (s)"), 0, 2)
            self.timeout_spin = number_spin(0.0, 600.0, float(thresholds.get("timeout_seconds", 5.0)), step=0.5, decimals=1, minimum_width=86)
            grid.addWidget(self.timeout_spin, 0, 3)
            grid.addWidget(field_label("When found"), 1, 0)
            self.found_combo = style_combo(QComboBox())
            self.found_combo.addItem("Continue to the next action", "continue")
            self.found_combo.addItem("Click the match, then continue", "click")
            grid.addWidget(self.found_combo, 1, 1, 1, 3)
            grid.addWidget(field_label("When missing"), 2, 0)
            self.missing_combo = style_combo(QComboBox())
            self.missing_combo.addItem("Stop the macro", "stop")
            self.missing_combo.addItem("Skip the next action", "skip_next")
            grid.addWidget(self.missing_combo, 2, 1, 1, 3)
            grid.setColumnStretch(1, 1)
            grid.setColumnStretch(3, 1)
            layout.addLayout(grid)
            layout.addWidget(hint_label("OpenCV compares the template with the whole current screen. No fixed coordinates are stored. 'Skip the next action' needs an action below this condition."))

        else:  # stop
            info = QLabel("Ends the macro run cleanly.\n\nUse it to stop a finite macro early, or as the 'else' branch of an image check.")
            info.setObjectName("muted")
            info.setWordWrap(True)
            layout.addWidget(info)

        layout.addStretch(1)
        return page

    def _sync_key_mode(self) -> None:
        hold = self.key_mode_combo.currentData() == "hold"
        for index in range(self.hold_row.count()):
            widget = self.hold_row.itemAt(index).widget()
            if widget is not None:
                widget.setEnabled(hold)
        self.hold_hint.setEnabled(hold)

    def _refresh_templates(self, select: str | None = None) -> None:
        current = select if select is not None else self.template_combo.currentData()
        names = self._templates_provider()
        self.template_combo.clear()
        for name in names:
            self.template_combo.addItem(name, name)
        if not names:
            self.template_combo.addItem("No templates yet — import an image", "")
        if current:
            index = self.template_combo.findData(current)
            if index >= 0:
                self.template_combo.setCurrentIndex(index)

    def _on_import_template(self) -> None:
        if self._import_callback is None:
            return
        name = self._import_callback()
        if name:
            self._refresh_templates(select=name)

    def _load_action(self, action: dict[str, Any]) -> None:
        action_type = action.get("type", "key")
        params = action.get("params", {}) or {}
        index = self.type_combo.findData(action_type)
        if index >= 0:
            self.type_combo.setCurrentIndex(index)
        self.type_combo.setEnabled(False)

        if action_type == "key":
            self.key_edit.setText(str(params.get("key", "")))
            mode = params.get("mode", "tap")
            self.key_mode_combo.setCurrentIndex(max(0, self.key_mode_combo.findData(mode)))
            low = float(params.get("duration_min", 0.5))
            self.hold_min.setValue(low)
            self.hold_max.setValue(float(params.get("duration_max", low)))
        elif action_type == "mouse_click":
            self.mouse_button_combo.setCurrentIndex(max(0, self.mouse_button_combo.findData(params.get("button", "left"))))
            self.mouse_clicks.setValue(int(params.get("clicks", 1)))
        elif action_type == "wait":
            self.wait_min.setValue(float(params.get("min_seconds", 1.0)))
            self.wait_max.setValue(float(params.get("max_seconds", params.get("min_seconds", 1.0))))
        elif action_type == "repeat":
            self.repeat_count.setValue(int(params.get("count", 2)))
        elif action_type == "image_condition":
            template = str(params.get("template", ""))
            self._refresh_templates(select=template)
            if template and self.template_combo.currentData() != template:
                self.template_combo.addItem(template, template)
                self.template_combo.setCurrentIndex(self.template_combo.count() - 1)
            self.threshold_spin.setValue(float(params.get("threshold", 0.82)))
            self.timeout_spin.setValue(float(params.get("timeout_seconds", 5.0)))
            self.found_combo.setCurrentIndex(max(0, self.found_combo.findData(params.get("on_found", "continue"))))
            self.missing_combo.setCurrentIndex(max(0, self.missing_combo.findData(params.get("on_not_found", "stop"))))

    def _on_type_changed(self, *args: Any) -> None:
        action_type = self.type_combo.currentData() or "key"
        self.stack.setCurrentIndex(self._stack_index.get(action_type, 0))

    # ------------------------------------------------------------------ result
    def _build_action(self) -> dict[str, Any]:
        action_type = self.type_combo.currentData()
        params: dict[str, Any]
        if action_type == "key":
            params = {
                "key": self.key_edit.text().strip(),
                "mode": self.key_mode_combo.currentData(),
            }
            if params["mode"] == "hold":
                params["duration_min"] = self.hold_min.value()
                params["duration_max"] = self.hold_max.value()
        elif action_type == "mouse_click":
            params = {"button": self.mouse_button_combo.currentData(), "clicks": self.mouse_clicks.value()}
        elif action_type == "wait":
            params = {"min_seconds": self.wait_min.value(), "max_seconds": self.wait_max.value()}
        elif action_type == "repeat":
            params = {"count": self.repeat_count.value()}
        elif action_type == "image_condition":
            params = {
                "template": self.template_combo.currentData() or "",
                "threshold": self.threshold_spin.value(),
                "timeout_seconds": self.timeout_spin.value(),
                "on_found": self.found_combo.currentData(),
                "on_not_found": self.missing_combo.currentData(),
            }
        else:
            params = {}
        return {"type": action_type, "params": params}

    def _on_accept(self) -> None:
        self._result = None
        raw = self._build_action()
        try:
            clean = normalize_action(raw, is_last=self._is_last)
        except MacroValidationError as exc:
            QMessageBox.warning(self, "Check this action", str(exc))
            return
        if clean["type"] == "repeat" and self._next_type is not None and self._next_type not in ("key", "mouse_click", "wait", "stop"):
            QMessageBox.warning(
                self,
                "Check this action",
                "Repeat must be followed by a keyboard input, mouse click, wait or stop action. "
                "Move it or change the action below it first.",
            )
            return
        self._result = clean
        self.accept()

    def result_action(self) -> dict[str, Any] | None:
        return copy.deepcopy(self._result)
