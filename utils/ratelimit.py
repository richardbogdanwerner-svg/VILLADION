"""Rate limiting for input events and macro cycles."""

from __future__ import annotations

import time


class InputPacer:
    """Keeps a minimum gap between two input events.

    The pacer only computes how long the next input must wait. The engine
    performs the wait through its interruptible sleep so Pause and Stop stay
    responsive.
    """

    def __init__(self, min_interval_seconds: float = 0.12) -> None:
        self.min_interval_seconds = max(0.0, float(min_interval_seconds))
        self._last_event: float | None = None

    def reset(self) -> None:
        self._last_event = None

    def delay_before_next(self) -> float:
        """Return seconds to wait before the next input is allowed."""
        if self._last_event is None or self.min_interval_seconds <= 0:
            return 0.0
        elapsed = time.monotonic() - self._last_event
        return max(0.0, self.min_interval_seconds - elapsed)

    def mark(self) -> None:
        """Record that an input event was just sent."""
        self._last_event = time.monotonic()
