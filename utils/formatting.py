"""Formatting helpers shared by UI and logs."""

from __future__ import annotations

from datetime import datetime


def format_clock(seconds: float) -> str:
    """Format seconds as HH:MM:SS (used for session duration)."""
    total = max(0, int(seconds))
    hours, remainder = divmod(total, 3600)
    minutes, secs = divmod(remainder, 60)
    return f"{hours:02d}:{minutes:02d}:{secs:02d}"


def format_runtime(seconds: float) -> str:
    """Format a long duration compactly, for example ``2h 14m``."""
    total = max(0, int(seconds))
    hours, remainder = divmod(total, 3600)
    minutes, secs = divmod(remainder, 60)
    if hours:
        return f"{hours}h {minutes:02d}m"
    if minutes:
        return f"{minutes}m {secs:02d}s"
    return f"{secs}s"


def format_local_datetime(value: str | None, with_seconds: bool = False) -> str:
    """Convert an ISO timestamp to a short local date and time."""
    if not value:
        return "—"
    try:
        parsed = datetime.fromisoformat(value)
    except (TypeError, ValueError):
        return str(value)
    if parsed.tzinfo is not None:
        parsed = parsed.astimezone()
    return parsed.strftime("%d %b %Y, %H:%M:%S" if with_seconds else "%d %b %Y, %H:%M")


def truncate(text: str, limit: int) -> str:
    text = str(text)
    if len(text) <= limit:
        return text
    return text[: max(0, limit - 1)].rstrip() + "…"
