"""Dark themes and the global stylesheet.

Three dark palettes are available: Deep Navy (default), Midnight and Graphite.
All three use the same layout and cyan-leaning accents. Search for
``build_stylesheet`` for the QSS rules.
"""

from __future__ import annotations

import re
from typing import Any

from PySide6.QtGui import QColor, QPalette
from PySide6.QtWidgets import QApplication

THEMES: dict[str, dict[str, Any]] = {
    "navy": {
        "label": "Deep Navy",
        "bg_top": "#08162a",
        "bg_bottom": "#050b15",
        "sidebar": "#071221",
        "accent": "#22d3ee",
        "accent_bright": "#67e8f9",
        "accent_dim": "rgba(34, 211, 238, 0.13)",
        "accent_border": "rgba(34, 211, 238, 0.34)",
        "accent_soft": "rgba(34, 211, 238, 0.20)",
        "text": "#e6f0fb",
        "text_soft": "#c4d4e6",
        "muted": "#8397b0",
        "white": "#f8fbff",
        "border": "rgba(135, 175, 220, 0.16)",
        "border_strong": "rgba(135, 185, 235, 0.28)",
        "input_bg": "rgba(4, 12, 24, 0.62)",
        "input_bg_focus": "rgba(5, 17, 32, 0.88)",
        "card_top": (21, 39, 64, 205),
        "card_bottom": (10, 22, 40, 195),
        "card_border": (135, 185, 235, 40),
        "card_highlight": (103, 232, 249, 70),
        "surface": "rgba(5, 14, 27, 0.55)",
        "success": "#34d399",
        "success_bg": "rgba(52, 211, 153, 0.12)",
        "success_border": "rgba(52, 211, 153, 0.36)",
        "warning": "#fbbf24",
        "warning_bg": "rgba(251, 191, 36, 0.12)",
        "warning_border": "rgba(251, 191, 36, 0.36)",
        "danger": "#f87171",
        "danger_bg": "rgba(248, 113, 113, 0.12)",
        "danger_border": "rgba(248, 113, 113, 0.40)",
        "info": "#7dd3fc",
        "info_bg": "rgba(125, 211, 252, 0.11)",
        "info_border": "rgba(125, 211, 252, 0.30)",
        "neutral_bg": "rgba(148, 163, 184, 0.10)",
        "neutral_border": "rgba(148, 163, 184, 0.28)",
        "menu_bg": "#0b1a2e",
        "palette_base": "#071322",
        "palette_button": "#102238",
    },
    "midnight": {
        "label": "Midnight Blue",
        "bg_top": "#0e0d2a",
        "bg_bottom": "#060612",
        "sidebar": "#0a0920",
        "accent": "#38bdf8",
        "accent_bright": "#7dd3fc",
        "accent_dim": "rgba(56, 189, 248, 0.13)",
        "accent_border": "rgba(56, 189, 248, 0.34)",
        "accent_soft": "rgba(56, 189, 248, 0.20)",
        "text": "#e9eaff",
        "text_soft": "#c7caed",
        "muted": "#8d93b8",
        "white": "#fafaff",
        "border": "rgba(150, 155, 230, 0.17)",
        "border_strong": "rgba(160, 170, 245, 0.30)",
        "input_bg": "rgba(8, 7, 27, 0.66)",
        "input_bg_focus": "rgba(12, 11, 38, 0.90)",
        "card_top": (30, 28, 68, 205),
        "card_bottom": (14, 13, 38, 195),
        "card_border": (150, 160, 235, 42),
        "card_highlight": (125, 211, 252, 70),
        "surface": "rgba(9, 8, 28, 0.55)",
        "success": "#34d399",
        "success_bg": "rgba(52, 211, 153, 0.12)",
        "success_border": "rgba(52, 211, 153, 0.36)",
        "warning": "#fbbf24",
        "warning_bg": "rgba(251, 191, 36, 0.12)",
        "warning_border": "rgba(251, 191, 36, 0.36)",
        "danger": "#fb7185",
        "danger_bg": "rgba(251, 113, 133, 0.12)",
        "danger_border": "rgba(251, 113, 133, 0.40)",
        "info": "#93c5fd",
        "info_bg": "rgba(147, 197, 253, 0.11)",
        "info_border": "rgba(147, 197, 253, 0.30)",
        "neutral_bg": "rgba(148, 163, 184, 0.10)",
        "neutral_border": "rgba(148, 163, 184, 0.28)",
        "menu_bg": "#12112f",
        "palette_base": "#0b0a24",
        "palette_button": "#1a1940",
    },
    "graphite": {
        "label": "Graphite Teal",
        "bg_top": "#111922",
        "bg_bottom": "#080b10",
        "sidebar": "#0b1219",
        "accent": "#2dd4bf",
        "accent_bright": "#5eead4",
        "accent_dim": "rgba(45, 212, 191, 0.13)",
        "accent_border": "rgba(45, 212, 191, 0.34)",
        "accent_soft": "rgba(45, 212, 191, 0.20)",
        "text": "#e8f0f7",
        "text_soft": "#c5d2de",
        "muted": "#8998a8",
        "white": "#f9fcff",
        "border": "rgba(150, 175, 200, 0.16)",
        "border_strong": "rgba(155, 190, 220, 0.28)",
        "input_bg": "rgba(6, 10, 15, 0.64)",
        "input_bg_focus": "rgba(8, 14, 20, 0.90)",
        "card_top": (27, 39, 52, 205),
        "card_bottom": (14, 22, 31, 195),
        "card_border": (150, 180, 205, 40),
        "card_highlight": (94, 234, 212, 62),
        "surface": "rgba(7, 11, 17, 0.55)",
        "success": "#34d399",
        "success_bg": "rgba(52, 211, 153, 0.12)",
        "success_border": "rgba(52, 211, 153, 0.36)",
        "warning": "#fbbf24",
        "warning_bg": "rgba(251, 191, 36, 0.12)",
        "warning_border": "rgba(251, 191, 36, 0.36)",
        "danger": "#f87171",
        "danger_bg": "rgba(248, 113, 113, 0.12)",
        "danger_border": "rgba(248, 113, 113, 0.40)",
        "info": "#7dd3fc",
        "info_bg": "rgba(125, 211, 252, 0.11)",
        "info_border": "rgba(125, 211, 252, 0.30)",
        "neutral_bg": "rgba(148, 163, 184, 0.10)",
        "neutral_border": "rgba(148, 163, 184, 0.28)",
        "menu_bg": "#121b25",
        "palette_base": "#0d151d",
        "palette_button": "#1a2632",
    },
}

_active_theme = "navy"


def set_active_theme(name: str) -> None:
    global _active_theme
    _active_theme = name if name in THEMES else "navy"


def active_theme_name() -> str:
    return _active_theme


def colors(theme: str | dict[str, Any] | None = None) -> dict[str, Any]:
    if isinstance(theme, dict):
        return theme
    return THEMES.get(theme or _active_theme, THEMES["navy"])


_RGBA_RE = re.compile(
    r"^rgba?\(\s*([0-9.]+)\s*,\s*([0-9.]+)\s*,\s*([0-9.]+)(?:\s*,\s*([0-9.]+))?\s*\)$", re.IGNORECASE
)


def qcolor(value: Any, alpha: int | None = None) -> QColor:
    """Create a QColor from hex, CSS ``rgb()``/``rgba()`` text or an (r, g, b, a) tuple."""
    if isinstance(value, (tuple, list)):
        r, g, b = int(value[0]), int(value[1]), int(value[2])
        a = int(value[3]) if len(value) > 3 else 255
        color = QColor(r, g, b, a)
    elif isinstance(value, str):
        match = _RGBA_RE.match(value.strip())
        if match:
            r, g, b = (int(round(float(match.group(i)))) for i in (1, 2, 3))
            css_alpha = float(match.group(4)) if match.group(4) is not None else 1.0
            color = QColor(max(0, min(255, r)), max(0, min(255, g)), max(0, min(255, b)), int(round(max(0.0, min(1.0, css_alpha)) * 255)))
        else:
            color = QColor(value)
    else:
        color = QColor(value)
    if alpha is not None:
        color.setAlpha(alpha)
    return color


_FONT_STACK = '"Segoe UI", "Inter", "Noto Sans", "DejaVu Sans", sans-serif'
_MONO_STACK = '"Cascadia Mono", "Consolas", "DejaVu Sans Mono", monospace'


def build_stylesheet(theme_name: str | None = None) -> str:
    c = colors(theme_name)
    qss = r"""
* { outline: none; }
QWidget {
    color: __TEXT__;
    font-family: __FONT__;
    font-size: 13px;
}
QMainWindow, QDialog { background-color: __BG_BOTTOM__; }
QWidget#root {
    background: qlineargradient(x1: 0, y1: 0, x2: 1, y2: 1, stop: 0 __BG_TOP__, stop: 1 __BG_BOTTOM__);
}
QWidget#sidebar {
    background: qlineargradient(x1: 0, y1: 0, x2: 0, y2: 1, stop: 0 __SIDEBAR__, stop: 1 __BG_BOTTOM__);
    border-right: 1px solid __BORDER__;
}
QLabel { background: transparent; }
#brandTitle { font-size: 17px; font-weight: 800; color: __WHITE__; }
#brandSub { font-size: 10px; font-weight: 600; color: __MUTED__; }
#versionLabel { font-size: 11px; color: __MUTED__; }
#pageTitle { font-size: 25px; font-weight: 700; color: __WHITE__; }
#pageSubtitle { font-size: 12px; color: __MUTED__; }
#h2 { font-size: 15px; font-weight: 700; color: __WHITE__; }
#h3 { font-size: 13px; font-weight: 700; color: __WHITE__; }
#smallCaps { font-size: 10px; font-weight: 700; color: __MUTED__; }
#muted { font-size: 12px; color: __MUTED__; }
#fieldLabel { font-size: 12px; font-weight: 600; color: __TEXT_SOFT__; }
#fieldHint { font-size: 11px; color: __MUTED__; }
#metricTitle { font-size: 10px; font-weight: 700; color: __MUTED__; }
#metricValue { font-size: 26px; font-weight: 700; color: __WHITE__; }
#metricSub { font-size: 11px; color: __MUTED__; }
#bigValue { font-size: 32px; font-weight: 800; color: __WHITE__; }
#monoValue { font-family: __MONO__; font-size: 13px; color: __TEXT__; }
QPushButton {
    background: rgba(255, 255, 255, 0.055);
    border: 1px solid __BORDER__;
    border-radius: 8px;
    padding: 7px 14px;
    color: __TEXT__;
    font-weight: 600;
    font-size: 12px;
    min-height: 18px;
}
QPushButton:hover { background: __ACCENT_DIM__; border: 1px solid __ACCENT_BORDER__; }
QPushButton:pressed { background: __ACCENT_SOFT__; }
QPushButton:focus { border: 1px solid __ACCENT_BORDER__; }
QPushButton:disabled { color: __MUTED__; background: rgba(255, 255, 255, 0.025); border: 1px solid rgba(135, 175, 220, 0.08); }
QPushButton[variant="primary"] {
    background: qlineargradient(x1: 0, y1: 0, x2: 0, y2: 1, stop: 0 __ACCENT_BRIGHT__, stop: 1 __ACCENT__);
    color: #03131d;
    border: 1px solid __ACCENT_BRIGHT__;
    font-weight: 700;
}
QPushButton[variant="primary"]:hover {
    background: qlineargradient(x1: 0, y1: 0, x2: 0, y2: 1, stop: 0 #ffffff, stop: 0.35 __ACCENT_BRIGHT__, stop: 1 __ACCENT__);
}
QPushButton[variant="primary"]:pressed { background: __ACCENT__; }
QPushButton[variant="primary"]:disabled { background: rgba(120, 145, 170, 0.16); color: rgba(180, 200, 220, 0.45); border: 1px solid rgba(135, 175, 220, 0.10); }
QPushButton[variant="danger"] {
    background: __DANGER_BG__;
    border: 1px solid __DANGER_BORDER__;
    color: #fecaca;
}
QPushButton[variant="danger"]:hover { background: rgba(248, 113, 113, 0.24); border: 1px solid rgba(248, 113, 113, 0.65); }
QPushButton[variant="dangerSolid"] {
    background: qlineargradient(x1: 0, y1: 0, x2: 0, y2: 1, stop: 0 #ef4444, stop: 1 #dc2626);
    color: #ffffff;
    border: 1px solid rgba(252, 165, 165, 0.55);
    font-weight: 700;
}
QPushButton[variant="dangerSolid"]:hover { background: #f05252; }
QPushButton[variant="ghost"] { background: transparent; border: 1px solid transparent; color: __MUTED__; }
QPushButton[variant="ghost"]:hover { background: rgba(255, 255, 255, 0.05); border: 1px solid __BORDER__; color: __TEXT__; }
QPushButton[variant="link"] { background: transparent; border: none; color: __ACCENT_BRIGHT__; padding: 2px 4px; font-weight: 600; }
QPushButton[variant="link"]:hover { color: __WHITE__; }
QPushButton[size="sm"] { padding: 4px 10px; font-size: 11px; border-radius: 6px; min-height: 16px; }
QLineEdit, QSpinBox, QDoubleSpinBox, QComboBox, QPlainTextEdit, QTextEdit {
    background: __INPUT_BG__;
    border: 1px solid __BORDER__;
    border-radius: 8px;
    padding: 6px 10px;
    color: __TEXT__;
    selection-background-color: __ACCENT__;
    selection-color: #03131d;
    min-height: 20px;
}
QLineEdit:hover, QSpinBox:hover, QDoubleSpinBox:hover, QComboBox:hover { border: 1px solid __BORDER_STRONG__; }
QLineEdit:focus, QSpinBox:focus, QDoubleSpinBox:focus, QComboBox:focus, QPlainTextEdit:focus, QTextEdit:focus {
    border: 1px solid __ACCENT__;
    background: __INPUT_BG_FOCUS__;
}
QLineEdit:disabled, QSpinBox:disabled, QDoubleSpinBox:disabled, QComboBox:disabled { color: __MUTED__; background: rgba(255, 255, 255, 0.025); }
QComboBox { padding-right: 26px; }
QComboBox::drop-down { border: none; width: 24px; subcontrol-origin: padding; subcontrol-position: center right; }
QComboBox QAbstractItemView {
    background: __MENU_BG__;
    border: 1px solid __BORDER_STRONG__;
    border-radius: 6px;
    selection-background-color: __ACCENT_DIM__;
    selection-color: __WHITE__;
    outline: 0;
    padding: 4px;
}
QSpinBox::up-button, QSpinBox::down-button, QDoubleSpinBox::up-button, QDoubleSpinBox::down-button { width: 0px; height: 0px; border: none; }
QListWidget, QTableWidget {
    background: __SURFACE__;
    border: 1px solid __BORDER__;
    border-radius: 10px;
    padding: 6px;
    outline: 0;
    alternate-background-color: transparent;
}
QListWidget::item {
    padding: 9px 10px;
    border-radius: 8px;
    color: __TEXT_SOFT__;
    margin: 2px 0px;
    border: 1px solid transparent;
}
QListWidget::item:hover { background: rgba(255, 255, 255, 0.045); color: __WHITE__; }
QListWidget::item:selected { background: __ACCENT_DIM__; border: 1px solid __ACCENT_BORDER__; color: __WHITE__; }
QTableWidget { border-radius: 10px; gridline-color: transparent; }
QTableWidget::item { padding: 7px 8px; border: none; color: __TEXT_SOFT__; }
QTableWidget::item:selected { background: __ACCENT_DIM__; color: __WHITE__; }
QHeaderView::section {
    background: transparent;
    color: __MUTED__;
    border: none;
    border-bottom: 1px solid __BORDER__;
    padding: 7px 8px;
    font-size: 10px;
    font-weight: 700;
}
QTableCornerButton::section { background: transparent; border: none; }
QScrollArea { background: transparent; border: none; }
QWidget#scrollContent { background: transparent; }
QScrollBar:vertical { background: transparent; width: 8px; margin: 2px; }
QScrollBar::handle:vertical { background: rgba(145, 175, 205, 0.26); border-radius: 4px; min-height: 28px; }
QScrollBar::handle:vertical:hover { background: rgba(145, 195, 225, 0.45); }
QScrollBar::add-line:vertical, QScrollBar::sub-line:vertical { height: 0px; border: none; background: transparent; }
QScrollBar::add-page:vertical, QScrollBar::sub-page:vertical { background: transparent; }
QScrollBar:horizontal { background: transparent; height: 8px; margin: 2px; }
QScrollBar::handle:horizontal { background: rgba(145, 175, 205, 0.26); border-radius: 4px; min-width: 28px; }
QScrollBar::add-line:horizontal, QScrollBar::sub-line:horizontal { width: 0px; border: none; background: transparent; }
QScrollBar::add-page:horizontal, QScrollBar::sub-page:horizontal { background: transparent; }
QSlider::groove:horizontal { height: 5px; background: rgba(255, 255, 255, 0.09); border-radius: 2px; }
QSlider::sub-page:horizontal { background: __ACCENT__; border-radius: 2px; }
QSlider::handle:horizontal { background: __WHITE__; border: 2px solid __ACCENT__; width: 13px; height: 13px; margin: -6px 0px; border-radius: 8px; }
QSlider::handle:horizontal:hover { border: 2px solid __ACCENT_BRIGHT__; }
QProgressBar { background: rgba(255, 255, 255, 0.075); border: none; border-radius: 3px; min-height: 6px; max-height: 6px; color: transparent; }
QProgressBar::chunk { border-radius: 3px; background: qlineargradient(x1: 0, y1: 0, x2: 1, y2: 0, stop: 0 __ACCENT__, stop: 1 __ACCENT_BRIGHT__); }
QToolTip { background-color: __MENU_BG__; color: __TEXT__; border: 1px solid __BORDER_STRONG__; padding: 5px 8px; }
QMessageBox { background-color: __BG_TOP__; }
QMessageBox QLabel { color: __TEXT__; }
QCheckBox { color: __TEXT__; spacing: 8px; }
QCheckBox::indicator { width: 15px; height: 15px; border-radius: 4px; border: 1px solid __BORDER_STRONG__; background: __INPUT_BG__; }
QCheckBox::indicator:checked { background: __ACCENT__; border: 1px solid __ACCENT_BRIGHT__; }
QLabel#statusPill {
    border-radius: 12px;
    padding: 5px 12px;
    font-size: 11px;
    font-weight: 700;
}
QLabel#statusPill[state="running"] { color: #6ee7b7; background: __SUCCESS_BG__; border: 1px solid __SUCCESS_BORDER__; }
QLabel#statusPill[state="starting"] { color: #fcd34d; background: __WARNING_BG__; border: 1px solid __WARNING_BORDER__; }
QLabel#statusPill[state="paused"] { color: #fcd34d; background: __WARNING_BG__; border: 1px solid __WARNING_BORDER__; }
QLabel#statusPill[state="stopped"] { color: __TEXT_SOFT__; background: __NEUTRAL_BG__; border: 1px solid __NEUTRAL_BORDER__; }
QPlainTextEdit#logView {
    font-family: __MONO__;
    font-size: 11px;
    background: rgba(3, 9, 18, 0.58);
    border: 1px solid __BORDER__;
    border-radius: 10px;
    padding: 8px;
    color: #a9c1da;
}
QPushButton#hotkeyButton {
    font-family: __MONO__;
    font-weight: 700;
    color: __ACCENT_BRIGHT__;
    background: __ACCENT_DIM__;
    border: 1px solid __ACCENT_BORDER__;
    min-width: 96px;
    padding: 6px 12px;
}
QPushButton#hotkeyButton:hover { background: __ACCENT_SOFT__; }
QPushButton#hotkeyButton[capturing="true"] { color: #03131d; background: __ACCENT__; border: 1px solid __ACCENT_BRIGHT__; }
QLabel#emergencyChip {
    font-family: __MONO__;
    font-weight: 700;
    font-size: 10px;
    color: #fca5a5;
    background: rgba(248, 113, 113, 0.12);
    border: 1px solid rgba(248, 113, 113, 0.35);
    border-radius: 6px;
    padding: 2px 7px;
}
QLabel#hintChip {
    font-size: 10px;
    font-weight: 700;
    color: __ACCENT_BRIGHT__;
    background: __ACCENT_DIM__;
    border: 1px solid __ACCENT_BORDER__;
    border-radius: 6px;
    padding: 2px 7px;
}
QLabel#statusOk { color: #6ee7b7; font-size: 12px; font-weight: 600; }
QLabel#statusWarn { color: #fcd34d; font-size: 12px; font-weight: 600; }
QLabel#statusError { color: #fca5a5; font-size: 12px; font-weight: 600; }
QLabel#warnChip {
    font-size: 11px;
    font-weight: 600;
    color: #fcd34d;
    background: __WARNING_BG__;
    border: 1px solid __WARNING_BORDER__;
    border-radius: 6px;
    padding: 5px 9px;
}
QLabel#errorChip {
    font-size: 11px;
    font-weight: 600;
    color: #fecaca;
    background: __DANGER_BG__;
    border: 1px solid __DANGER_BORDER__;
    border-radius: 6px;
    padding: 5px 9px;
}
QFrame#hline { background: __BORDER__; border: none; max-height: 1px; min-height: 1px; }
QFrame#sidebarDivider { background: __BORDER__; border: none; max-height: 1px; min-height: 1px; }
"""
    replacements = {
        "__TEXT__": c["text"],
        "__TEXT_SOFT__": c["text_soft"],
        "__MUTED__": c["muted"],
        "__WHITE__": c["white"],
        "__BG_TOP__": c["bg_top"],
        "__BG_BOTTOM__": c["bg_bottom"],
        "__SIDEBAR__": c["sidebar"],
        "__BORDER__": c["border"],
        "__BORDER_STRONG__": c["border_strong"],
        "__ACCENT__": c["accent"],
        "__ACCENT_BRIGHT__": c["accent_bright"],
        "__ACCENT_DIM__": c["accent_dim"],
        "__ACCENT_BORDER__": c["accent_border"],
        "__ACCENT_SOFT__": c["accent_soft"],
        "__INPUT_BG__": c["input_bg"],
        "__INPUT_BG_FOCUS__": c["input_bg_focus"],
        "__SURFACE__": c["surface"],
        "__MENU_BG__": c["menu_bg"],
        "__SUCCESS_BG__": c["success_bg"],
        "__SUCCESS_BORDER__": c["success_border"],
        "__WARNING_BG__": c["warning_bg"],
        "__WARNING_BORDER__": c["warning_border"],
        "__DANGER_BG__": c["danger_bg"],
        "__DANGER_BORDER__": c["danger_border"],
        "__NEUTRAL_BG__": c["neutral_bg"],
        "__NEUTRAL_BORDER__": c["neutral_border"],
        "__FONT__": _FONT_STACK,
        "__MONO__": _MONO_STACK,
    }
    for token, value in replacements.items():
        qss = qss.replace(token, value)
    return qss


def apply_theme(app: QApplication, theme_name: str) -> None:
    """Apply the palette, QSS and active theme used by custom-painted widgets."""
    name = theme_name if theme_name in THEMES else "navy"
    set_active_theme(name)
    c = colors(name)
    palette = QPalette()
    palette.setColor(QPalette.Window, QColor(c["bg_bottom"]))
    palette.setColor(QPalette.WindowText, QColor(c["text"]))
    palette.setColor(QPalette.Base, QColor(c["palette_base"]))
    palette.setColor(QPalette.AlternateBase, QColor(c["bg_top"]))
    palette.setColor(QPalette.Text, QColor(c["text"]))
    palette.setColor(QPalette.Button, QColor(c["palette_button"]))
    palette.setColor(QPalette.ButtonText, QColor(c["text"]))
    palette.setColor(QPalette.ToolTipBase, QColor(c["menu_bg"]))
    palette.setColor(QPalette.ToolTipText, QColor(c["text"]))
    palette.setColor(QPalette.Highlight, QColor(c["accent"]))
    palette.setColor(QPalette.HighlightedText, QColor("#03131d"))
    palette.setColor(QPalette.PlaceholderText, QColor(c["muted"]))
    palette.setColor(QPalette.Disabled, QPalette.Text, QColor(c["muted"]))
    palette.setColor(QPalette.Disabled, QPalette.ButtonText, QColor(c["muted"]))
    app.setPalette(palette)
    app.setStyleSheet(build_stylesheet(name))
