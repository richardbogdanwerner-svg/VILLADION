"""Template matching with OpenCV and PyAutoGUI screen capture."""

from __future__ import annotations

import logging
import math
import re
import shutil
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Callable

log = logging.getLogger("villadion.detector")

SUPPORTED_TEMPLATE_SUFFIXES = (".png", ".jpg", ".jpeg", ".bmp", ".webp")
_MAX_TEMPLATE_BYTES = 20 * 1024 * 1024


class ImageDetectionError(RuntimeError):
    """Screen capture, template loading or matching failed."""


@dataclass(frozen=True)
class Match:
    """Result of one template match. Coordinates are screen pixels."""

    found: bool
    confidence: float
    x: int = 0
    y: int = 0
    width: int = 0
    height: int = 0
    template: str = ""

    @property
    def center(self) -> tuple[int, int]:
        return (self.x + self.width // 2, self.y + self.height // 2)

    @property
    def score_percent(self) -> int:
        return int(round(self.confidence * 100))


def safe_template_name(name: str) -> str:
    """Reduce a file name to a safe template file name."""
    base = Path(str(name).replace("\\", "/")).name.strip()
    base = re.sub(r'[<>:"/\\|?*\x00-\x1f]', "_", base).strip(" .")
    if not base:
        base = "template.png"
    stem, suffix = Path(base).stem, Path(base).suffix.lower()
    if suffix not in SUPPORTED_TEMPLATE_SUFFIXES:
        suffix = ".png"
    stem = stem[:80] or "template"
    return f"{stem}{suffix}"


class ImageDetector:
    """Find template images inside the current screen with OpenCV.

    Only the current screen is searched (no hardcoded coordinates). Templates
    are cached in grayscale so repeated detection stays cheap.
    """

    def __init__(
        self,
        templates_dir: str | Path,
        screenshot_func: Callable[[], Any] | None = None,
    ) -> None:
        self.templates_dir = Path(templates_dir)
        self.templates_dir.mkdir(parents=True, exist_ok=True)
        self._screenshot_func = screenshot_func
        self._template_cache: dict[str, tuple[float, Any]] = {}

    # ------------------------------------------------------------------ templates
    def list_templates(self) -> list[str]:
        names = [
            path.name
            for path in self.templates_dir.iterdir()
            if path.is_file() and path.suffix.lower() in SUPPORTED_TEMPLATE_SUFFIXES and not path.name.startswith(".")
        ]
        return sorted(names, key=str.casefold)

    def resolve_template(self, name: str) -> Path:
        clean = str(name or "").strip()
        if (
            not clean
            or Path(clean).name != clean
            or "/" in clean
            or "\\" in clean
            or ".." in clean
            or ":" in clean
        ):
            raise ImageDetectionError("Template names must be plain file names from the template library.")
        path = self.templates_dir / clean
        if not path.is_file() or path.suffix.lower() not in SUPPORTED_TEMPLATE_SUFFIXES:
            raise ImageDetectionError(
                f"Template image '{clean}' was not found in the template library. "
                "Add it on the Image Recognition page."
            )
        return path

    def import_template(self, source: str | Path, name: str | None = None, *, overwrite: bool = False) -> str:
        """Copy an image into the template library after checking it decodes."""
        src = Path(source)
        if not src.is_file():
            raise ImageDetectionError(f"Image file not found: {src}")
        if src.stat().st_size > _MAX_TEMPLATE_BYTES:
            raise ImageDetectionError("Template images must be 20 MB or smaller.")
        wanted = safe_template_name(name or src.name)
        if not overwrite and (self.templates_dir / wanted).exists():
            raise FileExistsError(f"A template named '{wanted}' already exists.")
        try:
            cv2, np = self._cv()
            data = np.fromfile(str(src), dtype=np.uint8)
            image = cv2.imdecode(data, cv2.IMREAD_GRAYSCALE)
            if image is None or image.size == 0:
                raise ImageDetectionError("The file could not be decoded as an image.")
        except ImageDetectionError:
            raise
        except Exception as exc:
            raise ImageDetectionError(f"OpenCV could not read the image: {exc}") from None
        target = self.templates_dir / wanted
        shutil.copy2(src, target)
        self._template_cache.pop(wanted, None)
        log.info("Template imported: %s", wanted)
        return wanted

    def remove_template(self, name: str) -> None:
        path = self.resolve_template(name)
        path.unlink()
        self._template_cache.pop(name, None)
        log.info("Template removed: %s", name)

    def template_size(self, name: str) -> tuple[int, int] | None:
        """Return (width, height) of a template, or None if it is unreadable."""
        try:
            import cv2

            path = self.resolve_template(name)
            image = cv2.imdecode(self._np().fromfile(str(path), dtype=self._np().uint8), cv2.IMREAD_UNCHANGED)
            if image is None:
                return None
            return int(image.shape[1]), int(image.shape[0])
        except Exception:
            return None

    # ------------------------------------------------------------------ capture / match
    def _cv(self) -> tuple[Any, Any]:
        try:
            import cv2
            import numpy as np
        except Exception as exc:  # pragma: no cover - dependency missing
            raise ImageDetectionError(f"OpenCV is not available: {exc}") from None
        return cv2, np

    def _np(self) -> Any:
        return self._cv()[1]

    def capture_screen_rgb(self) -> Any:
        """Return the current screen as an RGB ``numpy`` array."""
        if self._screenshot_func is not None:
            try:
                image = self._screenshot_func()
                _, np = self._cv()
                return np.ascontiguousarray(np.asarray(image, dtype=np.uint8)[:, :, :3])
            except Exception as exc:
                raise ImageDetectionError(f"Screen capture failed: {exc}") from None
        try:
            import pyautogui

            image = pyautogui.screenshot()
            _, np = self._cv()
            return np.ascontiguousarray(np.asarray(image.convert("RGB"), dtype=np.uint8))
        except Exception as exc:
            raise ImageDetectionError(
                "Screen capture is not available. Run VILLADION in a normal desktop session "
                f"(capture error: {exc})."
            ) from None

    def _load_template_gray(self, name: str) -> Any:
        cv2, np = self._cv()
        path = self.resolve_template(name)
        try:
            mtime = path.stat().st_mtime
            cached = self._template_cache.get(name)
            if cached is not None and cached[0] == mtime:
                return cached[1]
            image = cv2.imdecode(np.fromfile(str(path), dtype=np.uint8), cv2.IMREAD_GRAYSCALE)
            if image is None or image.size == 0:
                raise ImageDetectionError(f"Template '{name}' is not a readable image.")
            self._template_cache[name] = (mtime, image)
            return image
        except ImageDetectionError:
            raise
        except Exception as exc:
            raise ImageDetectionError(f"Could not load template '{name}': {exc}") from None

    def find(self, template_name: str, threshold: float, *, screen_rgb: Any | None = None) -> Match:
        """Find ``template_name`` in a fresh screenshot or in ``screen_rgb``."""
        cv2, _ = self._cv()
        template = self._load_template_gray(template_name)
        threshold = min(0.999, max(0.0, float(threshold)))
        try:
            if screen_rgb is None:
                screen_rgb = self.capture_screen_rgb()
            screen_gray = cv2.cvtColor(screen_rgb, cv2.COLOR_RGB2GRAY)
            th, tw = template.shape[:2]
            sh, sw = screen_gray.shape[:2]
            if th > sh or tw > sw or th == 0 or tw == 0:
                return Match(False, 0.0, 0, 0, tw, th, template_name)
            result = cv2.matchTemplate(screen_gray, template, cv2.TM_CCOEFF_NORMED)
            _, max_value, _, max_location = cv2.minMaxLoc(result)
            confidence = 0.0 if not math.isfinite(max_value) else max(0.0, min(1.0, float(max_value)))
            if confidence < threshold:
                return Match(False, confidence, 0, 0, tw, th, template_name)
            return Match(True, confidence, int(max_location[0]), int(max_location[1]), int(tw), int(th), template_name)
        except ImageDetectionError:
            raise
        except Exception as exc:
            raise ImageDetectionError(f"Image matching failed: {exc}") from None
