"""Generate the VILLADION icon and Inno Setup artwork.

Run from the project folder with the runtime dependencies installed:

    python tools/generate_brand_assets.py

The script renders the same brand mark that the app draws in its sidebar.
It writes:
    assets/app.ico                      Multi-size Windows icon for the exe and installer
    assets/villadion.ico                Copy of app.ico for older references
    assets/villadion_icon_256.png       Large PNG of the icon for documentation
    assets/installer_wizard.bmp         Inno Setup side image (328 x 628, 2x for high DPI)
    assets/installer_wizard_small.bmp   Inno Setup small header image (110 x 110, 2x)
"""

from __future__ import annotations

import io
import os
import sys
from pathlib import Path

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

ROOT = Path(__file__).resolve().parents[1]
if str(ROOT) not in sys.path:
    sys.path.insert(0, str(ROOT))

from PIL import Image
from PySide6.QtCore import QBuffer, QByteArray, QIODevice, QPointF, QRectF, Qt
from PySide6.QtGui import QColor, QFont, QImage, QLinearGradient, QPainter, QPen, QRadialGradient
from PySide6.QtWidgets import QApplication

from ui.theme import colors, qcolor, set_active_theme
from ui.widgets import paint_brand_tile

ASSETS = ROOT / "assets"
BRAND_FONT_STACK = ["Segoe UI", "Inter", "DejaVu Sans"]


def _pil_from_qimage(image: QImage) -> Image.Image:
    data = QByteArray()
    buffer = QBuffer(data)
    buffer.open(QIODevice.OpenModeFlag.WriteOnly)
    image.save(buffer, "PNG")
    buffer.close()
    return Image.open(io.BytesIO(bytes(data))).convert("RGBA")


def _render_icon(size: int) -> Image.Image:
    image = QImage(size, size, QImage.Format.Format_ARGB32)
    image.fill(Qt.GlobalColor.transparent)
    painter = QPainter(image)
    paint_brand_tile(painter, float(size))
    painter.end()
    return _pil_from_qimage(image)


def _font(families: list[str], pixel_size: int, weight: QFont.Weight, spacing: float = 0.0) -> QFont:
    font = QFont()
    font.setFamilies(families)
    font.setPixelSize(pixel_size)
    font.setWeight(weight)
    if spacing:
        font.setLetterSpacing(QFont.SpacingType.AbsoluteSpacing, spacing)
    return font


def _draw_centered(painter: QPainter, text: str, y: float, color: QColor, font: QFont, width: int) -> None:
    painter.setFont(font)
    painter.setPen(color)
    metrics = painter.fontMetrics()
    text_width = metrics.horizontalAdvance(text)
    x = (width - text_width) / 2.0
    painter.drawText(QPointF(x, y), text)


def _render_wizard_image(width: int, height: int, *, large: bool, scale: int = 2) -> Image.Image:
    theme = colors("navy")
    image = QImage(width * scale, height * scale, QImage.Format.Format_RGB32)
    painter = QPainter(image)
    painter.setRenderHint(QPainter.RenderHint.Antialiasing, True)
    painter.setRenderHint(QPainter.RenderHint.TextAntialiasing, True)
    painter.setRenderHint(QPainter.RenderHint.SmoothPixmapTransform, True)
    painter.scale(float(scale), float(scale))

    # Deep navy gradient.
    gradient = QLinearGradient(0, 0, width * 0.35, height)
    gradient.setColorAt(0.0, QColor("#0a1a31"))
    gradient.setColorAt(0.55, QColor("#071326"))
    gradient.setColorAt(1.0, QColor("#040a14"))
    painter.fillRect(0, 0, width, height, gradient)

    if large:
        # Subtle cyan glow behind the mark.
        glow = QRadialGradient(QPointF(width * 0.5, height * 0.32), width * 0.78)
        glow.setColorAt(0.0, QColor(34, 211, 238, 62))
        glow.setColorAt(0.55, QColor(34, 211, 238, 14))
        glow.setColorAt(1.0, QColor(34, 211, 238, 0))
        painter.fillRect(0, 0, width, height, glow)

        # Fine futuristic grid lines.
        painter.setPen(QPen(QColor(103, 232, 249, 16), 1.0))
        step = 22
        for offset in range(-height, width + height, step):
            painter.drawLine(offset, 0, offset + height, height)
        for y in range(0, height, step):
            painter.drawLine(0, y, width, y)

        # Corner brackets.
        bracket = QColor(103, 232, 249, 120)
        pen = QPen(bracket, 1.4)
        painter.setPen(pen)
        m = 13
        length = 16
        for sx, sy, dx, dy in ((m, m, 1, 1), (width - m, m, -1, 1), (m, height - m, 1, -1), (width - m, height - m, -1, -1)):
            painter.drawLine(sx, sy, sx + dx * length, sy)
            painter.drawLine(sx, sy, sx, sy + dy * length)

        # Brand tile.
        tile = 82
        painter.save()
        painter.translate((width - tile) / 2.0, height * 0.16)
        paint_brand_tile(painter, float(tile))
        painter.restore()

        # Ring accent around the tile area.
        ring_pen = QPen(QColor(34, 211, 238, 58), 1.0)
        painter.setPen(ring_pen)
        painter.setBrush(Qt.BrushStyle.NoBrush)
        center_x = width / 2.0
        center_y = height * 0.16 + tile / 2.0
        painter.drawEllipse(QPointF(center_x, center_y), 62.0, 62.0)

        # Wordmark and tagline.
        _draw_centered(painter, "VILLADION", height * 0.575, QColor(theme["white"]), _font(BRAND_FONT_STACK, 21, QFont.Weight.Bold, 2.2), width)
        painter.setPen(QPen(QColor(34, 211, 238, 150), 1.2))
        painter.drawLine(width / 2 - 30, int(height * 0.605), width / 2 + 30, int(height * 0.605))
        _draw_centered(painter, "AUTOMATION SUITE", height * 0.645, QColor(theme["muted"]), _font(BRAND_FONT_STACK, 7, QFont.Weight.DemiBold, 1.7), width)

        # Footer version text.
        _draw_centered(painter, "v3.0.0  ·  LOCAL ONLY", height * 0.94, QColor(131, 151, 176, 190), _font(BRAND_FONT_STACK, 7, QFont.Weight.Medium, 0.9), width)
    else:
        # Small header tile with soft glow.
        glow = QRadialGradient(QPointF(width / 2.0, height / 2.0), width * 0.7)
        glow.setColorAt(0.0, QColor(34, 211, 238, 70))
        glow.setColorAt(1.0, QColor(34, 211, 238, 0))
        painter.fillRect(0, 0, width, height, glow)
        tile = 41
        x = (width - tile) // 2
        y = (height - tile) // 2
        painter.save()
        painter.translate(x, y)
        paint_brand_tile(painter, float(tile))
        painter.restore()

    painter.end()
    return _pil_from_qimage(image).convert("RGB")


def main() -> int:
    app = QApplication.instance() or QApplication([])
    set_active_theme("navy")
    ASSETS.mkdir(parents=True, exist_ok=True)

    sizes = (16, 24, 32, 48, 64, 128, 256)
    images = [_render_icon(size) for size in sizes]
    ico_path = ASSETS / "app.ico"
    images[-1].save(ico_path, format="ICO", sizes=[(s, s) for s in sizes], append_images=images[:-1])
    # Keep the descriptive file name for existing references and documentation.
    (ASSETS / "villadion.ico").write_bytes(ico_path.read_bytes())
    images[-1].save(ASSETS / "villadion_icon_256.png", format="PNG")

    wizard = _render_wizard_image(164, 314, large=True, scale=2)
    wizard.save(ASSETS / "installer_wizard.bmp", format="BMP")
    small = _render_wizard_image(55, 55, large=False, scale=2)
    small.save(ASSETS / "installer_wizard_small.bmp", format="BMP")

    print(f"Wrote {ico_path.relative_to(ROOT)}")
    print(f"Wrote {(ASSETS / 'villadion.ico').relative_to(ROOT)}")
    print(f"Wrote {(ASSETS / 'villadion_icon_256.png').relative_to(ROOT)}")
    print(f"Wrote {(ASSETS / 'installer_wizard.bmp').relative_to(ROOT)}")
    print(f"Wrote {(ASSETS / 'installer_wizard_small.bmp').relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
