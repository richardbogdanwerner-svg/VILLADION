"""Color and palette data shared by the Color Tracking Engine and its UI.

RGB and BGR values are plain tuples. A color profile stores RGB values so it
stays readable in JSON; the tracking engine converts them with OpenCV.
"""

from __future__ import annotations

import colorsys
import json
import math
import os
import re
import tempfile
import uuid
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

COLOR_PROFILE_SCHEMA = "villadion-color-profile/v1"
SUPPORTED_PROFILE_VERSIONS = (1,)
_NAME_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9 ._-]{0,63}$")


def clamp_int(value: Any, low: int, high: int, default: int) -> int:
    """Return an int clamped to ``[low, high]``, or ``default`` when invalid."""
    try:
        if isinstance(value, bool):
            raise TypeError
        number = int(value)
        if isinstance(value, float) and not float(value).is_integer():
            raise ValueError
    except (TypeError, ValueError):
        return default
    return max(low, min(high, number))


def rgb_to_hsv(rgb: tuple[int, int, int]) -> tuple[int, int, int]:
    """Convert ``(r, g, b)`` in 0-255 to OpenCV-style H (0-179), S, V (0-255)."""
    red, green, blue = (max(0, min(255, int(c))) for c in rgb[:3])
    hue, saturation, value = colorsys.rgb_to_hsv(red / 255.0, green / 255.0, blue / 255.0)
    return (int(round(hue * 179)), int(round(saturation * 255)), int(round(value * 255)))


def hsv_to_rgb(hue: int, saturation: int, value: int) -> tuple[int, int, int]:
    """Convert OpenCV-style HSV values back to an RGB tuple."""
    red, green, blue = colorsys.hsv_to_rgb(
        (max(0, min(179, int(hue))) / 179.0),
        max(0, min(255, int(saturation))) / 255.0,
        max(0, min(255, int(value))) / 255.0,
    )
    return (int(round(red * 255)), int(round(green * 255)), int(round(blue * 255)))


def rgb_distance(first: tuple[int, int, int], second: tuple[int, int, int]) -> float:
    """Euclidean distance between two RGB triples (0-441.7)."""
    return math.sqrt(
        (int(first[0]) - int(second[0])) ** 2
        + (int(first[1]) - int(second[1])) ** 2
        + (int(first[2]) - int(second[2])) ** 2
    )


def _normalise_rgb(value: Any) -> tuple[int, int, int]:
    if isinstance(value, (tuple, list)) and len(value) >= 3:
        return (clamp_int(value[0], 0, 255, 0), clamp_int(value[1], 0, 255, 0), clamp_int(value[2], 0, 255, 0))
    if isinstance(value, str):
        text = value.strip()
        if text.startswith("#"):
            text = text[1:]
        if len(text) == 6:
            try:
                return (int(text[0:2], 16), int(text[2:4], 16), int(text[4:6], 16))
            except ValueError:
                pass
        if len(text) == 3:
            try:
                return (int(text[0] * 2, 16), int(text[1] * 2, 16), int(text[2] * 2, 16))
            except ValueError:
                pass
    raise ValueError("color must be an RGB list or a #rrggbb string")


def _normalise_intervals(value: Any) -> list[HueInterval]:
    """Build a list of :class:`HueInterval` from user input."""
    raw = value if isinstance(value, (list, tuple)) else [value]
    intervals: list[HueInterval] = []
    for item in raw:
        if isinstance(item, dict):
            low = _normalise_rgb(item.get("low") or item.get("lower"))
            high = _normalise_rgb(item.get("high") or item.get("upper"))
        else:
            if not isinstance(item, (tuple, list)) or len(item) < 2:
                raise ValueError("each hue interval needs a low and a high color")
            low = _normalise_rgb(item[0])
            high = _normalise_rgb(item[1])
        intervals.append(HueInterval.from_colors(low, high))
    if not intervals:
        raise ValueError("at least one hue interval is required")
    return intervals


@dataclass(frozen=True)
class HueInterval:
    """One inclusive HSV interval. ``low_h > high_h`` means the hue crosses 0/179."""

    low_h: int
    low_s: int
    low_v: int
    high_h: int
    high_s: int
    high_v: int

    @classmethod
    def from_colors(cls, low_rgb: tuple[int, int, int], high_rgb: tuple[int, int, int]) -> "HueInterval":
        lh, ls, lv = rgb_to_hsv(low_rgb)
        hh, hs, hv = rgb_to_hsv(high_rgb)
        return cls(lh, ls, lv, hh, hs, hv)

    def as_dict(self) -> dict[str, Any]:
        low = hsv_to_rgb(self.low_h, self.low_s, self.low_v)
        high = hsv_to_rgb(self.high_h, self.high_s, self.high_v)
        return {"low": list(low), "high": list(high)}

    @classmethod
    def from_dict(cls, data: Any) -> "HueInterval":
        if not isinstance(data, dict):
            raise ValueError("hue interval must be an object")
        if "low" in data or "high" in data:
            low = _normalise_rgb(data.get("low"))
            high = _normalise_rgb(data.get("high"))
            return cls.from_colors(low, high)
        if all(key in data for key in ("low_h", "low_s", "low_v", "high_h", "high_s", "high_v")):
            return cls(
                clamp_int(data["low_h"], 0, 179, 0),
                clamp_int(data["low_s"], 0, 255, 0),
                clamp_int(data["low_v"], 0, 255, 0),
                clamp_int(data["high_h"], 0, 179, 179),
                clamp_int(data["high_s"], 0, 255, 255),
                clamp_int(data["high_v"], 0, 255, 255),
            )
        raise ValueError("hue interval needs 'low'/'high' or low_h..high_v keys")

    def contains(self, hue: int, saturation: int, value: int) -> bool:
        """Return True when the triple falls inside this interval."""
        if not (self.low_s <= saturation <= self.high_s and self.low_v <= value <= self.high_v):
            return False
        if self.low_h <= self.high_h:
            return self.low_h <= hue <= self.high_h
        # Wraps around the red/blue boundary.
        return hue >= self.low_h or hue <= self.high_h

    def to_rgb(self) -> tuple[tuple[int, int, int], tuple[int, int, int]]:
        return (
            hsv_to_rgb(self.low_h, self.low_s, self.low_v),
            hsv_to_rgb(self.high_h, self.high_s, self.high_v),
        )


def default_intervals_for(rgb: tuple[int, int, int], spread: int = 18) -> list[HueInterval]:
    """Build one interval around ``rgb`` with a symmetric hue spread.

    Colors near the red/blue boundary get two intervals so the wrap is covered.
    """
    hue, saturation, value = rgb_to_hsv(rgb)
    low_s = max(0, saturation - spread)
    high_s = min(255, saturation + spread)
    low_v = max(0, value - spread)
    high_v = min(255, value + spread)
    half = max(0, min(90, spread))
    if hue - half < 0:
        return [
            HueInterval(179 + (hue - half), low_s, low_v, 179, high_s, high_v),
            HueInterval(0, low_s, low_v, hue + half, high_s, high_v),
        ]
    if hue + half > 179:
        return [
            HueInterval(hue - half, low_s, low_v, 179, high_s, high_v),
            HueInterval(0, low_s, low_v, hue + half - 180, high_s, high_v),
        ]
    return [HueInterval(hue - half, low_s, low_v, hue + half, high_s, high_v)]


def mask_for_intervals(hsv: Any, intervals: list[HueInterval]) -> Any:
    """Return an OpenCV mask (255/0) where any interval matches the HSV array."""
    import cv2
    import numpy as np

    mask = np.zeros(hsv.shape[:2], dtype=np.uint8)
    for interval in intervals:
        if interval.low_h <= interval.high_h:
            lower = (interval.low_h, interval.low_s, interval.low_v)
            upper = (interval.high_h, interval.high_s, interval.high_v)
            mask |= cv2.inRange(hsv, lower, upper)
        else:
            low_part = np.zeros_like(hsv, dtype=np.uint8)
            high_part = np.zeros_like(hsv, dtype=np.uint8)
            cv2.inRange(hsv, (interval.low_h, interval.low_s, interval.low_v), (179, interval.high_s, interval.high_v), low_part)
            cv2.inRange(hsv, (0, interval.low_s, interval.low_v), (interval.high_h, interval.high_s, interval.high_v), high_part)
            mask |= low_part | high_part
    return mask


def apply_morphology(mask: Any, kernel_size: int) -> Any:
    """Clean a binary mask with an opening and a closing operation."""
    import cv2

    if kernel_size <= 0:
        return mask
    kernel = cv2.getStructuringElement(cv2.MORPH_ELLIPSE, (kernel_size, kernel_size))
    cleaned = cv2.morphologyEx(mask, cv2.MORPH_OPEN, kernel)
    return cv2.morphologyEx(cleaned, cv2.MORPH_CLOSE, kernel)


def bgr_to_hsv(bgr: Any) -> Any:
    """Convert a BGR image (or single BGR pixel array) to OpenCV HSV."""
    import cv2

    return cv2.cvtColor(bgr, cv2.COLOR_BGR2HSV)


@dataclass
class ColorProfile:
    """A named, versioned color tracking profile."""

    id: str
    name: str
    rgb: tuple[int, int, int] = (0, 255, 0)
    intervals: list[HueInterval] = field(default_factory=list)
    min_area: int = 40
    max_area: int = 200000
    min_aspect_ratio: float = 0.15
    max_aspect_ratio: float = 6.67
    morphology: int = 2
    roi: tuple[int, int, int, int] | None = None
    max_age_seconds: float = 0.6
    reacquisition_seconds: float = 1.0
    fps: float = 10.0
    schema: str = COLOR_PROFILE_SCHEMA
    version: int = 1

    def __post_init__(self) -> None:
        if not self.intervals:
            self.intervals = default_intervals_for(self.rgb)

    # ------------------------------------------------------------------ conversion
    def to_dict(self) -> dict[str, Any]:
        return {
            "schema": self.schema,
            "version": self.version,
            "id": self.id,
            "name": self.name,
            "color_rgb": list(self.rgb),
            "intervals": [interval.as_dict() for interval in self.intervals],
            "min_area": self.min_area,
            "max_area": self.max_area,
            "min_aspect_ratio": self.min_aspect_ratio,
            "max_aspect_ratio": self.max_aspect_ratio,
            "morphology": self.morphology,
            "roi": list(self.roi) if self.roi else None,
            "max_age_seconds": self.max_age_seconds,
            "reacquisition_seconds": self.reacquisition_seconds,
            "fps": self.fps,
        }

    @classmethod
    def from_dict(cls, data: Any) -> "ColorProfile":
        if not isinstance(data, dict):
            raise ValueError("profile must be a JSON object")
        schema = data.get("schema")
        if schema is not None and schema != COLOR_PROFILE_SCHEMA:
            raise ValueError(f"unsupported profile schema: {schema!r}")
        version = data.get("version", 1)
        if version not in SUPPORTED_PROFILE_VERSIONS:
            raise ValueError(f"unsupported profile version: {version!r}")
        name = data.get("name")
        if not isinstance(name, str) or not _NAME_RE.match(name):
            raise ValueError(
                "profile name is required and may only contain letters, digits, spaces, dot, dash and underscore"
            )
        rgb = _normalise_rgb(data.get("color_rgb", data.get("rgb", (0, 255, 0))))
        raw_intervals = data.get("intervals")
        intervals = default_intervals_for(rgb) if raw_intervals is None else [HueInterval.from_dict(item) for item in raw_intervals]
        if not intervals:
            raise ValueError("a profile needs at least one hue interval")
        profile_id = str(data.get("id") or "").strip() or uuid.uuid4().hex
        roi = data.get("roi")
        return cls(
            id=profile_id,
            name=name.strip(),
            rgb=rgb,
            intervals=intervals,
            min_area=clamp_int(data.get("min_area"), 1, 20_000_000, 40),
            max_area=clamp_int(data.get("max_area"), 1, 200_000_000, 200_000),
            min_aspect_ratio=float(data.get("min_aspect_ratio", 0.15)),
            max_aspect_ratio=float(data.get("max_aspect_ratio", 6.67)),
            morphology=clamp_int(data.get("morphology"), 0, 5, 2),
            roi=tuple(clamp_int(v, 0, 100000, 0) for v in roi) if isinstance(roi, (list, tuple)) and len(roi) == 4 else None,
            max_age_seconds=float(data.get("max_age_seconds", 0.6)),
            reacquisition_seconds=float(data.get("reacquisition_seconds", 1.0)),
            fps=float(data.get("fps", 10.0)),
        )

    @property
    def label(self) -> str:
        return f"{self.name} ({self.rgb[0]:02x}{self.rgb[1]:02x}{self.rgb[2]:02x})"


class ColorProfileStore:
    """Read and write color profiles as JSON files in a user-data directory."""

    def __init__(self, directory: str | Path) -> None:
        self.directory = Path(directory)
        self.directory.mkdir(parents=True, exist_ok=True)

    def path(self, profile_id: str) -> Path:
        safe = "".join(char for char in str(profile_id) if char.isalnum() or char in "-_")[:64] or "profile"
        return self.directory / f"{safe}.json"

    def list(self) -> list[ColorProfile]:
        profiles: list[ColorProfile] = []
        for path in sorted(self.directory.glob("*.json")):
            try:
                profiles.append(ColorProfile.from_dict(self._read(path)))
            except Exception as exc:
                print(f"Could not read color profile {path.name}: {exc}")
        return profiles

    def _read(self, path: Path) -> Any:
        return json.loads(path.read_text(encoding="utf-8"))

    def load(self, profile_id: str) -> ColorProfile | None:
        path = self.path(profile_id)
        if not path.exists():
            return None
        return ColorProfile.from_dict(self._read(path))

    def save(self, profile: ColorProfile) -> None:
        payload = json.dumps(profile.to_dict(), indent=2)
        target = self.path(profile.id)
        # Atomic replace: write next to the target, then move it into place.
        fd, temporary = tempfile.mkstemp(dir=self.directory, prefix=".profile-", suffix=".tmp")
        try:
            with os.fdopen(fd, "w", encoding="utf-8") as handle:
                handle.write(payload)
                handle.flush()
                os.fsync(handle.fileno())
            os.replace(temporary, target)
        finally:
            if os.path.exists(temporary):
                os.unlink(temporary)

    def delete(self, profile_id: str) -> bool:
        path = self.path(profile_id)
        if not path.exists():
            return False
        path.unlink()
        return True

    def duplicate(self, profile: ColorProfile, name: str | None = None) -> ColorProfile:
        clone = ColorProfile.from_dict(profile.to_dict())
        clone.id = uuid.uuid4().hex
        clone.name = (name or f"{profile.name} copy")[:80]
        self.save(clone)
        return clone


def save_profiles(profiles: list[ColorProfile], directory: str | Path) -> None:
    """Replace all profiles in ``directory`` with the given list."""
    store = ColorProfileStore(directory)
    for path in store.directory.glob("*.json"):
        path.unlink()
    for profile in profiles:
        store.save(profile)


def load_profiles(directory: str | Path) -> list[ColorProfile]:
    return ColorProfileStore(directory).list()


__all__ = [
    "COLOR_PROFILE_SCHEMA",
    "ColorProfile",
    "ColorProfileStore",
    "HueInterval",
    "apply_morphology",
    "bgr_to_hsv",
    "clamp_int",
    "default_intervals_for",
    "hsv_to_rgb",
    "load_profiles",
    "mask_for_intervals",
    "rgb_distance",
    "rgb_to_hsv",
    "save_profiles",
]