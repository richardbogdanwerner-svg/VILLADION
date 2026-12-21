"""Build a macro from the Fishing Macro page configuration."""

from __future__ import annotations

from typing import Any

from macro_engine.models import Macro

FISHING_MACRO_ID = "fishing-workflow"
FISHING_MACRO_NAME = "VILLADION Fishing"


def build_fishing_macro(config: dict[str, Any]) -> Macro:
    """Turn the fishing settings into a validated macro.

    One cycle: tap the cast key, wait, hold (or tap) the reel key, wait, then
    the engine repeats the cycle. With ``randomize`` off, the minimum value of
    each range is used as a fixed delay.
    """
    cast_key = str(config["cast_key"])
    reel_key = str(config["reel_key"])
    randomize = bool(config.get("randomize", True))

    def pair(low_key: str, high_key: str) -> tuple[float, float]:
        low = float(config[low_key])
        high = float(config[high_key])
        if not randomize:
            high = low
        return low, max(low, high)

    cast_low, cast_high = pair("cast_delay_min", "cast_delay_max")
    reel_low, reel_high = pair("reel_hold_min", "reel_hold_max")
    cycle_low, cycle_high = pair("cycle_delay_min", "cycle_delay_max")

    actions: list[dict[str, Any]] = [
        {"type": "key", "params": {"key": cast_key, "mode": "tap"}},
        {"type": "wait", "params": {"min_seconds": cast_low, "max_seconds": cast_high}},
        {
            "type": "key",
            "params": {
                "key": reel_key,
                "mode": "hold",
                "duration_min": reel_low,
                "duration_max": reel_high,
            },
        },
        {"type": "wait", "params": {"min_seconds": cycle_low, "max_seconds": cycle_high}},
    ]
    data = {
        "id": FISHING_MACRO_ID,
        "name": FISHING_MACRO_NAME,
        "description": "Generated from the Fishing Macro page. Cast, wait, reel, wait, repeat.",
        "repeat_count": int(config.get("repeat_count", 0)),
        "actions": actions,
    }
    return Macro.from_dict(data)


def describe_fishing_steps(config: dict[str, Any], display_key) -> list[tuple[str, str]]:
    """Return numbered step texts for the Fishing Macro page."""
    randomize = bool(config.get("randomize", True))

    def range_text(low_key: str, high_key: str) -> str:
        low = float(config[low_key])
        high = float(config[high_key]) if randomize else low
        if abs(high - low) < 0.0005:
            return f"{low:.2f} s"
        return f"{low:.2f}–{high:.2f} s"

    cast_key = display_key(str(config["cast_key"]))
    reel_key = display_key(str(config["reel_key"]))
    repeat = int(config.get("repeat_count", 0))
    repeat_text = "then repeat without a limit" if repeat == 0 else f"then repeat up to {repeat} times in total"
    return [
        ("Cast", f"Tap [{cast_key}]."),
        ("Bite wait", f"Wait {range_text('cast_delay_min', 'cast_delay_max')}."),
        ("Reel", f"Hold [{reel_key}] for {range_text('reel_hold_min', 'reel_hold_max')}."),
        ("Recover", f"Wait {range_text('cycle_delay_min', 'cycle_delay_max')}, {repeat_text}."),
    ]
