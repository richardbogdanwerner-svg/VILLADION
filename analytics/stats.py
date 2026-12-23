"""Thread-safe statistics storage (cycles, sessions, runtime)."""

from __future__ import annotations

import copy
import logging
from datetime import date, datetime, timedelta
from pathlib import Path
from typing import Any

from config.defaults import utc_now_iso
from utils.io import atomic_write_json, read_json

log = logging.getLogger("villadion.stats")

_MAX_RECENT_SESSIONS = 30
_DAILY_KEEP_DAYS = 60


def _today_key() -> str:
    return date.today().isoformat()


def _empty_data() -> dict[str, Any]:
    return {
        "version": 1,
        "total_cycles": 0,
        "total_sessions": 0,
        "total_runtime_seconds": 0.0,
        "today": {"date": _today_key(), "cycles": 0, "runtime_seconds": 0.0, "sessions": 0},
        "macros": {},
        "daily": {},
        "recent_sessions": [],
        "updated_at": utc_now_iso(),
    }


class StatsStore:
    """Keep lifetime totals, per-macro totals and recent sessions in JSON."""

    def __init__(self, path: str | Path) -> None:
        self.path = Path(path)
        self._data = self._load()
        self._roll_day()

    # ------------------------------------------------------------------ loading
    def _load(self) -> dict[str, Any]:
        data = _empty_data()
        if not self.path.exists():
            return data
        try:
            raw = read_json(self.path)
            if not isinstance(raw, dict):
                raise ValueError("statistics file is not an object")
            data["total_cycles"] = max(0, int(raw.get("total_cycles", 0)))
            data["total_sessions"] = max(0, int(raw.get("total_sessions", 0)))
            data["total_runtime_seconds"] = max(0.0, float(raw.get("total_runtime_seconds", 0.0)))
            today = raw.get("today") if isinstance(raw.get("today"), dict) else {}
            data["today"] = {
                "date": str(today.get("date", _today_key())),
                "cycles": max(0, int(today.get("cycles", 0))),
                "runtime_seconds": max(0.0, float(today.get("runtime_seconds", 0.0))),
                "sessions": max(0, int(today.get("sessions", 0))),
            }
            macros = raw.get("macros") if isinstance(raw.get("macros"), dict) else {}
            for macro_id, entry in macros.items():
                if isinstance(entry, dict):
                    data["macros"][str(macro_id)] = {
                        "name": str(entry.get("name", "Macro")),
                        "cycles": max(0, int(entry.get("cycles", 0))),
                        "runtime_seconds": max(0.0, float(entry.get("runtime_seconds", 0.0))),
                        "sessions": max(0, int(entry.get("sessions", 0))),
                    }
            daily = raw.get("daily") if isinstance(raw.get("daily"), dict) else {}
            for day, entry in daily.items():
                if isinstance(entry, dict):
                    data["daily"][str(day)] = {
                        "cycles": max(0, int(entry.get("cycles", 0))),
                        "runtime_seconds": max(0.0, float(entry.get("runtime_seconds", 0.0))),
                    }
            recent = raw.get("recent_sessions") if isinstance(raw.get("recent_sessions"), list) else []
            data["recent_sessions"] = [item for item in recent if isinstance(item, dict)][: _MAX_RECENT_SESSIONS]
            data["updated_at"] = str(raw.get("updated_at", utc_now_iso()))
        except Exception as exc:
            stamp = datetime.now().strftime("%Y%m%d_%H%M%S")
            try:
                self.path.replace(self.path.with_name(f"stats.corrupt_{stamp}.json"))
            except OSError:
                pass
            log.warning("Statistics file was unreadable (%s); starting fresh.", exc)
            return _empty_data()
        return data

    def _roll_day(self) -> None:
        today = _today_key()
        if self._data["today"].get("date") != today:
            self._data["today"] = {"date": today, "cycles": 0, "runtime_seconds": 0.0, "sessions": 0}

    def _save(self) -> None:
        self._data["updated_at"] = utc_now_iso()
        try:
            atomic_write_json(self.path, self._data)
        except OSError:
            log.exception("Could not save statistics")

    # ------------------------------------------------------------------ recording
    def record_cycle(self, macro_id: str, macro_name: str) -> None:
        self._roll_day()
        self._data["total_cycles"] += 1
        today = self._data["today"]
        today["cycles"] += 1
        day = self._data["daily"].setdefault(_today_key(), {"cycles": 0, "runtime_seconds": 0.0})
        day["cycles"] += 1
        macro = self._data["macros"].setdefault(
            str(macro_id), {"name": macro_name, "cycles": 0, "runtime_seconds": 0.0, "sessions": 0}
        )
        macro["name"] = macro_name
        macro["cycles"] += 1
        self._save()

    def record_session(
        self,
        macro_id: str,
        macro_name: str,
        cycles: int,
        duration_seconds: float,
        status: str,
        started_at: str | None = None,
        ended_at: str | None = None,
    ) -> None:
        self._roll_day()
        duration = round(max(0.0, float(duration_seconds)), 3)
        ended = ended_at or utc_now_iso()
        started = started_at or ended
        self._data["total_sessions"] += 1
        self._data["total_runtime_seconds"] = round(self._data["total_runtime_seconds"] + duration, 3)
        today = self._data["today"]
        today["sessions"] += 1
        today["runtime_seconds"] = round(today["runtime_seconds"] + duration, 3)
        day = self._data["daily"].setdefault(_today_key(), {"cycles": 0, "runtime_seconds": 0.0})
        day["runtime_seconds"] = round(day["runtime_seconds"] + duration, 3)
        macro = self._data["macros"].setdefault(
            str(macro_id), {"name": macro_name, "cycles": 0, "runtime_seconds": 0.0, "sessions": 0}
        )
        macro["name"] = macro_name
        macro["sessions"] += 1
        macro["runtime_seconds"] = round(macro["runtime_seconds"] + duration, 3)

        self._data["recent_sessions"].insert(
            0,
            {
                "macro_id": str(macro_id),
                "macro_name": macro_name,
                "cycles": max(0, int(cycles)),
                "duration_seconds": duration,
                "status": str(status),
                "started_at": started,
                "ended_at": ended,
            },
        )
        del self._data["recent_sessions"][_MAX_RECENT_SESSIONS:]
        self._prune_daily()
        self._save()

    def _prune_daily(self) -> None:
        cutoff = (date.today() - timedelta(days=_DAILY_KEEP_DAYS)).isoformat()
        for day in [key for key in self._data["daily"] if key < cutoff]:
            del self._data["daily"][day]

    def reset(self) -> None:
        self._data = _empty_data()
        self._save()

    # ------------------------------------------------------------------ reading
    def snapshot(self, days: int = 14) -> dict[str, Any]:
        """Return a deep copy with today's rolled counters and a filled daily list."""
        self._roll_day()
        data = copy.deepcopy(self._data)
        series: list[dict[str, Any]] = []
        today = date.today()
        for offset in range(days - 1, -1, -1):
            day = (today - timedelta(days=offset)).isoformat()
            entry = self._data["daily"].get(day, {})
            series.append({"date": day, "cycles": int(entry.get("cycles", 0))})
        data["daily_series"] = series
        metrics = sorted(
            data["macros"].values(), key=lambda item: (-int(item.get("cycles", 0)), str(item.get("name", "")).casefold())
        )
        data["macro_rows"] = metrics
        return data

    @property
    def total_cycles(self) -> int:
        return int(self._data["total_cycles"])

    @property
    def total_sessions(self) -> int:
        return int(self._data["total_sessions"])

    @property
    def total_runtime_seconds(self) -> float:
        return float(self._data["total_runtime_seconds"])
