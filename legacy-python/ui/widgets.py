"""Reusable widgets: glass cards, navigation buttons, toggles and inputs."""

from __future__ import annotations

from typing import Any

from PySide6.QtCore import (
    Property,
    QEasingCurve,
    QEvent,
    QPointF,
    QPropertyAnimation,
    QRectF,
    QSize,
    Qt,
    Signal,
)
from PySide6.QtGui import (
    QColor,
    QFont,
    QIcon,
    QKeyEvent,
    QLinearGradient,
    QPainter,
    QPainterPath,
    QPen,
    QPixmap,
)
from PySide6.QtWidgets import (
    QAbstractButton,
    QAbstractSpinBox,
    QDoubleSpinBox,
    QFrame,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QPushButton,
    QSizePolicy,
    QSpinBox,
    QVBoxLayout,
    QWidget,
)

from ui.theme import active_theme_name, colors, qcolor
from utils.hotkeys import display_hotkey, normalize_hotkey

NAV_ITEMS: list[tuple[str, str, str]] = [
    ("01", "Dashboard", "Overview of the current automation session"),
    ("02", "Fishing Macro", "Configure and run the fishing workflow"),
    ("03", "Macro Editor", "Build, save and organise custom macros"),
    ("04", "Image Recognition", "Manage templates and test visual detection"),
    ("05", "Statistics", "Cycles, sessions and history"),
    ("06", "Settings", "Hotkeys, safety, appearance and backups"),
]


# ---------------------------------------------------------------------- helpers
def repolish(widget: QWidget) -> None:
    style = widget.style()
    style.unpolish(widget)
    style.polish(widget)
    widget.update()


def make_button(text: str, variant: str = "", *, small: bool = False, tooltip: str = "") -> QPushButton:
    button = QPushButton(text)
    if variant:
        button.setProperty("variant", variant)
    if small:
        button.setProperty("size", "sm")
    button.setCursor(Qt.CursorShape.PointingHandCursor)
    if tooltip:
        button.setToolTip(tooltip)
    return button


def caps_label(text: str, object_name: str = "smallCaps") -> QLabel:
    label = QLabel(text.upper())
    label.setObjectName(object_name)
    font = label.font()
    font.setPointSizeF(8.0)
    font.setWeight(QFont.Weight.Bold)
    font.setLetterSpacing(QFont.SpacingType.AbsoluteSpacing, 1.1)
    label.setFont(font)
    return label


def field_label(text: str) -> QLabel:
    label = QLabel(text)
    label.setObjectName("fieldLabel")
    return label


def hint_label(text: str, *, word_wrap: bool = True) -> QLabel:
    label = QLabel(text)
    label.setObjectName("fieldHint")
    label.setWordWrap(word_wrap)
    return label


def hline() -> QFrame:
    line = QFrame()
    line.setObjectName("hline")
    line.setFrameShape(QFrame.Shape.NoFrame)
    line.setSizePolicy(QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Fixed)
    return line


def line_edit(placeholder: str = "") -> QLineEdit:
    edit = QLineEdit()
    edit.setPlaceholderText(placeholder)
    edit.setMinimumHeight(34)
    return edit


def number_spin(
    minimum: float,
    maximum: float,
    value: float,
    *,
    step: float = 1.0,
    decimals: int = 0,
    suffix: str = "",
    minimum_width: int = 96,
) -> QAbstractSpinBox:
    """Create a compact spin box without arrow buttons."""
    if decimals > 0:
        box = QDoubleSpinBox()
        box.setDecimals(decimals)
        box.setRange(float(minimum), float(maximum))
        box.setSingleStep(float(step))
        box.setValue(float(value))
    else:
        box = QSpinBox()
        box.setRange(int(minimum), int(maximum))
        box.setSingleStep(int(step))
        box.setValue(int(round(value)))
    box.setButtonSymbols(QAbstractSpinBox.ButtonSymbols.NoButtons)
    box.setKeyboardTracking(False)
    box.setMinimumHeight(34)
    box.setMinimumWidth(minimum_width)
    box.setAlignment(Qt.AlignmentFlag.AlignRight)
    if suffix:
        box.setSuffix(suffix)
    return box


# ---------------------------------------------------------------------- glass card
class GlassCard(QFrame):
    """A rounded, semi-transparent panel with a soft border and top highlight."""

    def __init__(self, parent: QWidget | None = None, *, padding: int = 18, radius: int = 16, margins=None) -> None:
        super().__init__(parent)
        self._radius = radius
        self.setAttribute(Qt.WidgetAttribute.WA_StyledBackground, False)
        self.setAutoFillBackground(False)
        self.body = QVBoxLayout(self)
        if margins is not None:
            left, top, right, bottom = margins
            self.body.setContentsMargins(left, top, right, bottom)
        else:
            self.body.setContentsMargins(padding, padding, padding, padding)
        self.body.setSpacing(10)

    def paintEvent(self, event) -> None:  # noqa: N802 (Qt naming)
        theme = colors()
        painter = QPainter(self)
        painter.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        rect = QRectF(self.rect()).adjusted(0.5, 0.5, -0.5, -0.5)
        radius = float(self._radius)
        path = QPainterPath()
        path.addRoundedRect(rect, radius, radius)

        gradient = QLinearGradient(rect.topLeft(), rect.bottomLeft())
        gradient.setColorAt(0.0, qcolor(theme["card_top"]))
        gradient.setColorAt(1.0, qcolor(theme["card_bottom"]))
        painter.fillPath(path, gradient)

        painter.setPen(QPen(qcolor(theme["card_border"]), 1.0))
        painter.drawPath(path)

        # Thin highlight along the top edge for a glass-like finish.
        if rect.width() > radius * 2 + 12:
            highlight = QLinearGradient(rect.left() + radius, 0, rect.right() - radius, 0)
            highlight.setColorAt(0.0, QColor(255, 255, 255, 0))
            highlight.setColorAt(0.5, qcolor(theme["card_highlight"]))
            highlight.setColorAt(1.0, QColor(255, 255, 255, 0))
            painter.setPen(QPen(highlight, 1.0))
            painter.drawLine(QPointF(rect.left() + radius, rect.top() + 1.0), QPointF(rect.right() - radius, rect.top() + 1.0))
        painter.end()


class MetricCard(GlassCard):
    """A dashboard card with an uppercase title, a large value and a note."""

    def __init__(self, title: str, value: str = "—", sub: str = "", *, dot_color: str | None = None) -> None:
        super().__init__(padding=16, radius=16)
        self.body.setSpacing(4)
        header = QHBoxLayout()
        header.setContentsMargins(0, 0, 0, 0)
        header.setSpacing(6)
        self.title_label = caps_label(title, "metricTitle")
        header.addWidget(self.title_label)
        header.addStretch(1)
        self.dot = QLabel()
        self.dot.setFixedSize(8, 8)
        self.dot.setStyleSheet(
            f"background-color: {dot_color or colors()['accent']}; border-radius: 4px;"
        )
        header.addWidget(self.dot)
        self.body.addLayout(header)
        self.value_label = QLabel(value)
        self.value_label.setObjectName("metricValue")
        self.body.addWidget(self.value_label)
        self.sub_label = QLabel(sub)
        self.sub_label.setObjectName("metricSub")
        self.body.addWidget(self.sub_label)
        self.setMinimumHeight(110)

    def set_dot(self, color: str) -> None:
        self.dot.setStyleSheet(f"background-color: {color}; border-radius: 4px;")

    def set_value(self, value: str, sub: str | None = None) -> None:
        self.value_label.setText(value)
        if sub is not None:
            self.sub_label.setText(sub)
            self.sub_label.setToolTip(sub)


class StatusPill(QLabel):
    """Small coloured status indicator."""

    _TEXT = {
        "stopped": "●  Stopped",
        "starting": "●  Starting",
        "running": "●  Running",
        "paused": "●  Paused",
    }

    def __init__(self, state: str = "stopped") -> None:
        super().__init__()
        self.setObjectName("statusPill")
        self.setAlignment(Qt.AlignmentFlag.AlignCenter)
        self.set_state(state)

    def set_state(self, state: str) -> None:
        key = state if state in self._TEXT else "stopped"
        self.setProperty("state", key)
        self.setText(self._TEXT[key])
        repolish(self)


# ---------------------------------------------------------------------- custom-painted controls
class NavButton(QPushButton):
    """Sidebar navigation button with a numbered label and selected marker."""

    def __init__(self, number: str, text: str, parent: QWidget | None = None) -> None:
        super().__init__(text, parent)
        self._number = number
        self._hovered = False
        self.setCheckable(True)
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self.setFixedHeight(46)
        self.setSizePolicy(QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Fixed)
        self.setAccessibleName(text)

    def enterEvent(self, event: QEvent) -> None:  # noqa: N802
        self._hovered = True
        self.update()
        super().enterEvent(event)

    def leaveEvent(self, event: QEvent) -> None:  # noqa: N802
        self._hovered = False
        self.update()
        super().leaveEvent(event)

    def sizeHint(self) -> QSize:  # noqa: N802
        return QSize(210, 46)

    def paintEvent(self, event) -> None:  # noqa: N802
        theme = colors()
        selected = self.isChecked()
        painter = QPainter(self)
        painter.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        rect = QRectF(self.rect()).adjusted(10, 2, -10, -2)
        radius = 10.0
        path = QPainterPath()
        path.addRoundedRect(rect, radius, radius)

        if selected:
            painter.fillPath(path, qcolor(theme["accent_dim"]))
            painter.setPen(QPen(qcolor(theme["accent_border"]), 1.0))
            painter.drawPath(path)
            bar = QRectF(rect.left() + 1.0, rect.top() + 11.0, 3.0, rect.height() - 22.0)
            bar_path = QPainterPath()
            bar_path.addRoundedRect(bar, 1.5, 1.5)
            painter.fillPath(bar_path, qcolor(theme["accent"]))
        elif self._hovered:
            painter.fillPath(path, QColor(255, 255, 255, 11))

        number_font = QFont(self.font())
        number_font.setPointSizeF(8.5)
        number_font.setWeight(QFont.Weight.Bold)
        painter.setFont(number_font)
        painter.setPen(qcolor(theme["accent_bright"] if selected else theme["muted"]))
        painter.drawText(QRectF(rect.left() + 16, rect.top(), 26, rect.height()), Qt.AlignmentFlag.AlignVCenter, self._number)

        title_font = QFont(self.font())
        title_font.setPointSizeF(10.5)
        title_font.setWeight(QFont.Weight.DemiBold if selected else QFont.Weight.Medium)
        painter.setFont(title_font)
        painter.setPen(qcolor(theme["white"] if selected else theme["text_soft"]))
        painter.drawText(
            QRectF(rect.left() + 48, rect.top(), rect.width() - 58, rect.height()),
            Qt.AlignmentFlag.AlignVCenter | Qt.AlignmentFlag.AlignLeft,
            self.text(),
        )
        painter.end()


def paint_brand_tile(painter: QPainter, size: float) -> None:
    """Paint the VILLADION mark in a square of ``size`` pixels.

    The mark is a cyan rounded tile with a sharp dark V monogram and a small
    diamond above it. The same function draws the sidebar logo and the app icon.
    """
    theme = colors()
    s = float(size)
    painter.setRenderHint(QPainter.RenderHint.Antialiasing, True)
    rect = QRectF(s * 0.025, s * 0.025, s * 0.95, s * 0.95)
    gradient = QLinearGradient(rect.topLeft(), rect.bottomRight())
    gradient.setColorAt(0.0, qcolor(theme["accent_bright"]))
    gradient.setColorAt(0.55, qcolor(theme["accent"]))
    gradient.setColorAt(1.0, QColor("#0ea5c6"))
    path = QPainterPath()
    path.addRoundedRect(rect, s * 0.24, s * 0.24)
    painter.fillPath(path, gradient)

    # Soft inner edge for a polished tile look.
    painter.setPen(QPen(QColor(255, 255, 255, 70), max(0.8, s * 0.018)))
    painter.setBrush(Qt.BrushStyle.NoBrush)
    inner = QRectF(s * 0.055, s * 0.055, s * 0.89, s * 0.89)
    inner_path = QPainterPath()
    inner_path.addRoundedRect(inner, s * 0.21, s * 0.21)
    painter.drawPath(inner_path)

    ink = QColor(4, 19, 33, 245)
    painter.setPen(Qt.PenStyle.NoPen)
    painter.setBrush(ink)
    # Diamond above the V: a small futuristic crest.
    cx, cy, r = s * 0.50, s * 0.205, s * 0.062
    diamond = QPainterPath()
    diamond.moveTo(cx, cy - r)
    diamond.lineTo(cx + r, cy)
    diamond.lineTo(cx, cy + r)
    diamond.lineTo(cx - r, cy)
    diamond.closeSubpath()
    painter.drawPath(diamond)

    # Angular V monogram.
    v_path = QPainterPath()
    v_path.moveTo(s * 0.275, s * 0.335)
    v_path.lineTo(s * 0.50, s * 0.725)
    v_path.lineTo(s * 0.725, s * 0.335)
    pen = QPen(ink, s * 0.105)
    pen.setCapStyle(Qt.PenCapStyle.SquareCap)
    pen.setJoinStyle(Qt.PenJoinStyle.MiterJoin)
    painter.setPen(pen)
    painter.setBrush(Qt.BrushStyle.NoBrush)
    painter.drawPath(v_path)


class LogoMark(QWidget):
    """Brand mark: the cyan VILLADION tile."""

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.setFixedSize(40, 40)

    def paintEvent(self, event) -> None:  # noqa: N802
        painter = QPainter(self)
        paint_brand_tile(painter, float(min(self.width(), self.height())))
        painter.end()


class ToggleSwitch(QAbstractButton):
    """Animated pill toggle used for on/off settings."""

    def __init__(self, parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self.setCheckable(True)
        self.setFixedSize(44, 24)
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self._offset = 0.0
        self._anim = QPropertyAnimation(self, b"offset", self)
        self._anim.setDuration(130)
        self._anim.setEasingCurve(QEasingCurve.Type.OutCubic)
        self.toggled.connect(self._animate)

    def _get_offset(self) -> float:
        return self._offset

    def _set_offset(self, value: float) -> None:
        self._offset = float(value)
        self.update()

    offset = Property(float, _get_offset, _set_offset)

    def _animate(self, checked: bool) -> None:
        self._anim.stop()
        self._anim.setStartValue(self._offset)
        self._anim.setEndValue(1.0 if checked else 0.0)
        self._anim.start()

    def set_value(self, checked: bool) -> None:
        """Set the state without emitting ``toggled`` (used when loading settings)."""
        self.blockSignals(True)
        self.setChecked(bool(checked))
        self.blockSignals(False)
        self._anim.stop()
        self._set_offset(1.0 if checked else 0.0)

    def value(self) -> bool:
        return self.isChecked()

    def paintEvent(self, event) -> None:  # noqa: N802
        theme = colors()
        painter = QPainter(self)
        painter.setRenderHint(QPainter.RenderHint.Antialiasing, True)
        track = QRectF(1, 2, self.width() - 2, self.height() - 4)
        radius = track.height() / 2.0
        path = QPainterPath()
        path.addRoundedRect(track, radius, radius)
        if self.isChecked():
            gradient = QLinearGradient(track.topLeft(), track.topRight())
            gradient.setColorAt(0.0, qcolor(theme["accent_bright"]))
            gradient.setColorAt(1.0, qcolor(theme["accent"]))
            painter.fillPath(path, gradient)
            painter.setPen(QPen(qcolor(theme["accent_bright"]), 1.0))
        else:
            painter.fillPath(path, QColor(255, 255, 255, 24))
            painter.setPen(QPen(qcolor(theme["neutral_border"]), 1.0))
        painter.drawPath(path)

        diameter = track.height() - 6
        x = track.left() + 3 + self._offset * (track.width() - 6 - diameter)
        knob = QRectF(x, track.top() + 3, diameter, diameter)
        painter.setPen(Qt.PenStyle.NoPen)
        painter.setBrush(QColor(4, 19, 29, 235) if self.isChecked() else QColor(214, 226, 240, 235))
        painter.drawEllipse(knob)
        painter.end()


class _CaptureButton(QPushButton):
    captured = Signal(str)
    cancelled = Signal()

    def __init__(self, text: str) -> None:
        super().__init__(text)
        self.setObjectName("hotkeyButton")
        self._capturing = False
        self.setFocusPolicy(Qt.FocusPolicy.StrongFocus)
        self.setCursor(Qt.CursorShape.PointingHandCursor)
        self.clicked.connect(self._on_clicked)

    def _on_clicked(self) -> None:
        if self._capturing:
            self._stop_capture()
            self.cancelled.emit()
        else:
            self._begin_capture()
            self.setFocus(Qt.FocusReason.MouseFocusReason)

    def _begin_capture(self) -> None:
        self._capturing = True
        self.setText("Press a key…")
        self.setProperty("capturing", True)
        repolish(self)

    def _stop_capture(self) -> None:
        self._capturing = False
        self.setProperty("capturing", False)
        repolish(self)

    def keyPressEvent(self, event: QKeyEvent) -> None:  # noqa: N802
        if not self._capturing:
            super().keyPressEvent(event)
            return
        if event.isAutoRepeat():
            return
        key = event.key()
        if key == Qt.Key.Key_Escape:
            self._stop_capture()
            self.cancelled.emit()
            return
        mapped: str | None = None
        for index in range(1, 13):
            qt_key = getattr(Qt.Key, f"Key_F{index}", None)
            if qt_key is not None and key == qt_key:
                mapped = f"f{index}"
                break
        if mapped is None and key == getattr(Qt.Key, "Key_Pause", None):
            mapped = "pause"
        if mapped is None and key == getattr(Qt.Key, "Key_ScrollLock", None):
            mapped = "scroll_lock"
        if mapped is not None:
            self._stop_capture()
            self.captured.emit(mapped)
        else:
            self.setText("Use F1–F12…")

    def focusOutEvent(self, event: QEvent) -> None:  # noqa: N802
        if self._capturing:
            self._stop_capture()
            self.cancelled.emit()
        super().focusOutEvent(event)


class HotkeyEdit(QWidget):
    """Displays a hotkey button. Click it and press F1-F12, Pause or Scroll Lock."""

    changed = Signal(str)

    def __init__(self, value: str = "f8", parent: QWidget | None = None) -> None:
        super().__init__(parent)
        self._value = normalize_hotkey(value) or "f8"
        layout = QHBoxLayout(self)
        layout.setContentsMargins(0, 0, 0, 0)
        layout.setSpacing(8)
        self._button = _CaptureButton(display_hotkey(self._value))
        self._button.setToolTip("Click, then press F1–F12, Pause or Scroll Lock. Press Esc to cancel.")
        self._button.captured.connect(self._on_captured)
        self._button.cancelled.connect(self._on_cancelled)
        layout.addWidget(self._button)
        self._hint = hint_label("Click to change", word_wrap=False)
        layout.addWidget(self._hint)
        layout.addStretch(1)

    def value(self) -> str:
        return self._value

    def set_value(self, value: str) -> None:
        self._value = normalize_hotkey(value)
        self._button._stop_capture()
        self._button.setText(display_hotkey(self._value))

    def _on_captured(self, key: str) -> None:
        self._value = normalize_hotkey(key)
        self._button.setText(display_hotkey(self._value))
        self._hint.setText("Click to change")
        self.changed.emit(self._value)

    def _on_cancelled(self) -> None:
        self._button.setText(display_hotkey(self._value))
        self._hint.setText("Click to change")


def make_app_icon() -> QIcon:
    """Build the VILLADION application icon at runtime (no external asset needed)."""
    icon = QIcon()
    for size in (16, 24, 32, 48, 64, 128, 256):
        pixmap = QPixmap(size, size)
        pixmap.fill(Qt.GlobalColor.transparent)
        painter = QPainter(pixmap)
        paint_brand_tile(painter, float(size))
        painter.end()
        icon.addPixmap(pixmap)
    return icon


def safe_set_text(label: QLabel, text: str, tooltip_limit: int = 0) -> None:
    label.setText(text)
    if tooltip_limit and len(text) > tooltip_limit:
        label.setToolTip(text)
    else:
        label.setToolTip("")
