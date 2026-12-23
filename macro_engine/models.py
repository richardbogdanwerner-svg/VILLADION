"""Macro and action models with validation and JSON conversion."""

from __future__ import annotations

import copy
import re
import uuid
from dataclasses import dataclass, field
from typing import Any

from config.defaults import KEY_NAME_RE, utc_now_iso
from macro_engine.errors import MacroValidationError

SCHEMA = "villadion-macro/v1"
ID_RE = re.compile(r"^[A-Za-z0-9_-]{1,64}$")
TEMPLATE_NAME_RE = re.compile(r"^[^/\\:*?\"<>|]+\.(png|jpg|jpeg|bmp|webp)$", re.IGNORECASE)

ACTION_TYPES = ("key", "mouse_click", "wait", "repeat", "image_condition", "stop")
ACTION_TYPE_LABELS = {
    "key": "Keyboard input",
    "mouse_click": "Mouse click",
    "wait": "Wait / Delay",
    "repeat": "Repeat next action",
    "image_condition": "Image condition",
    "stop": "Stop macro",
}
MOUSE_BUTTONS = ("left", "right", "middle")


def new_macro_id() -> str:
    return uuid.uuid4().hex


def _number(params: dict[str, Any], key: str, default: float, low: float, high: float, prefix: str) -> float:
    value = params.get(key, default)
    try:
        if isinstance(value, bool):
            raise TypeError
        number = float(value)
        if number != number or number in (float("inf"), float("-inf")):
            raise ValueError
    except (TypeError, ValueError):
        raise MacroValidationError(f"{prefix}'{key}' must be a number.") from None
    if not (low <= number <= high):
        raise MacroValidationError(f"{prefix}'{key}' must be between {low:g} and {high:g}.")
    return round(number, 3)


def _integer(params: dict[str, Any], key: str, default: int, low: int, high: int, prefix: str) -> int:
    value = params.get(key, default)
    if isinstance(value, bool):
        raise MacroValidationError(f"{prefix}'{key}' must be a whole number.")
    try:
        number = int(value)
        if isinstance(value, float) and not value.is_integer():
            raise ValueError
    except (TypeError, ValueError):
        raise MacroValidationError(f"{prefix}'{key}' must be a whole number.") from None
    if not (low <= number <= high):
        raise MacroValidationError(f"{prefix}'{key}' must be between {low} and {high}.")
    return number


def normalize_action(data: Any, *, is_last: bool = False, index: int | None = None) -> dict[str, Any]:
    """Validate one action and return a clean ``{"type", "params"}`` dict."""
    prefix = f"Action {index + 1}: " if index is not None else "Action: "
    if not isinstance(data, dict):
        raise MacroValidationError(f"{prefix}must be a JSON object.")
    action_type = str(data.get("type", "")).strip().lower()
    raw_params = data.get("params", {})
    if raw_params is None:
        raw_params = {}
    if not isinstance(raw_params, dict):
        raise MacroValidationError(f"{prefix}'params' must be an object.")
    params: dict[str, Any] = {}

    if action_type == "key":
        key = raw_params.get("key")
        if not isinstance(key, str) or not KEY_NAME_RE.match(key.strip()):
            raise MacroValidationError(
                f"{prefix}key name is missing or invalid. Use a PyAutoGUI key name such as 1, e, space or enter."
            )
        mode = str(raw_params.get("mode", "tap")).strip().lower()
        if mode not in ("tap", "hold"):
            raise MacroValidationError(f"{prefix}key mode must be 'tap' or 'hold'.")
        params = {"key": key.strip(), "mode": mode}
        if mode == "hold":
            low = _number(raw_params, "duration_min", 0.5, 0.01, 600.0, prefix)
            high = _number(raw_params, "duration_max", low, 0.01, 600.0, prefix)
            if low > high:
                raise MacroValidationError(f"{prefix}hold minimum must not be greater than the maximum.")
            params["duration_min"] = low
            params["duration_max"] = high

    elif action_type == "wait":
        low = _number(raw_params, "min_seconds", 1.0, 0.0, 3600.0, prefix)
        high = _number(raw_params, "max_seconds", low, 0.0, 3600.0, prefix)
        if low > high:
            raise MacroValidationError(f"{prefix}wait minimum must not be greater than the maximum.")
        params = {"min_seconds": low, "max_seconds": high}

    elif action_type == "mouse_click":
        button = str(raw_params.get("button", "left")).strip().lower()
        if button not in MOUSE_BUTTONS:
            raise MacroValidationError(f"{prefix}mouse button must be left, right or middle.")
        clicks = _integer(raw_params, "clicks", 1, 1, 5, prefix)
        params = {"button": button, "clicks": clicks}

    elif action_type == "repeat":
        if is_last:
            raise MacroValidationError(f"{prefix}Repeat needs an action below it to repeat.")
        params = {"count": _integer(raw_params, "count", 2, 1, 10000, prefix)}

    elif action_type == "image_condition":
        template = raw_params.get("template")
        if not isinstance(template, str) or not template.strip():
            raise MacroValidationError(f"{prefix}choose a template image.")
        template = template.strip()
        if "/" in template or "\\" in template or ".." in template or len(template) > 120:
            raise MacroValidationError(f"{prefix}template must be a file name from the template library, not a path.")
        threshold = _number(raw_params, "threshold", 0.82, 0.30, 0.99, prefix)
        timeout = _number(raw_params, "timeout_seconds", 5.0, 0.0, 600.0, prefix)
        on_found = str(raw_params.get("on_found", "continue")).strip().lower()
        if on_found not in ("continue", "click"):
            raise MacroValidationError(f"{prefix}'on_found' must be 'continue' or 'click'.")
        on_not_found = str(raw_params.get("on_not_found", "stop")).strip().lower()
        if on_not_found not in ("skip_next", "stop"):
            raise MacroValidationError(f"{prefix}'on_not_found' must be 'skip_next' or 'stop'.")
        if on_not_found == "skip_next" and is_last:
            raise MacroValidationError(f"{prefix}'Skip next action' needs an action below this condition.")
        params = {
            "template": template,
            "threshold": threshold,
            "timeout_seconds": timeout,
            "on_found": on_found,
            "on_not_found": on_not_found,
        }

    elif action_type == "stop":
        params = {}

    else:
        raise MacroValidationError(
            f"{prefix}unknown action type '{action_type}'. Allowed: {', '.join(ACTION_TYPES)}."
        )

    return {"type": action_type, "params": params}


def normalize_macro(data: Any) -> dict[str, Any]:
    """Validate a macro dict and return a clean copy. Missing ID/timestamps are filled."""
    if not isinstance(data, dict):
        raise MacroValidationError("Macro must be a JSON object.")
    name = data.get("name")
    if not isinstance(name, str) or not name.strip():
        raise MacroValidationError("Macro name is required.")
    name = name.strip()
    if len(name) > 80:
        raise MacroValidationError("Macro name must be 80 characters or fewer.")

    description = data.get("description", "")
    if description is None:
        description = ""
    if not isinstance(description, str):
        raise MacroValidationError("Macro description must be text.")
    description = description.strip()
    if len(description) > 400:
        raise MacroValidationError("Macro description must be 400 characters or fewer.")

    repeat_count = data.get("repeat_count", 1)
    if isinstance(repeat_count, bool):
        raise MacroValidationError("Repeat count must be a whole number (0 = unlimited).")
    try:
        repeat_count = int(repeat_count)
        if isinstance(data.get("repeat_count"), float) and not float(data.get("repeat_count")).is_integer():
            raise ValueError
    except (TypeError, ValueError):
        raise MacroValidationError("Repeat count must be a whole number (0 = unlimited).") from None
    if not (0 <= repeat_count <= 100000):
        raise MacroValidationError("Repeat count must be between 0 and 100000. Use 0 for unlimited.")

    raw_actions = data.get("actions")
    if not isinstance(raw_actions, list) or not raw_actions:
        raise MacroValidationError("A macro needs at least one action.")
    if len(raw_actions) > 200:
        raise MacroValidationError("A macro can have at most 200 actions.")
    actions: list[dict[str, Any]] = []
    for index, raw in enumerate(raw_actions):
        actions.append(normalize_action(raw, is_last=index == len(raw_actions) - 1, index=index))
    for index, action in enumerate(actions[:-1]):
        if action["type"] == "repeat" and actions[index + 1]["type"] not in ("key", "mouse_click", "wait", "stop"):
            raise MacroValidationError(
                f"Action {index + 1}: Repeat must be followed by a keyboard input, mouse click, wait or stop action."
            )

    macro_id = str(data.get("id", "")).strip()
    if not ID_RE.match(macro_id):
        macro_id = new_macro_id()
    created_at = data.get("created_at") if isinstance(data.get("created_at"), str) else utc_now_iso()
    updated_at = data.get("updated_at") if isinstance(data.get("updated_at"), str) else utc_now_iso()

    return {
        "schema": SCHEMA,
        "id": macro_id,
        "name": name,
        "description": description,
        "repeat_count": repeat_count,
        "actions": actions,
        "created_at": created_at,
        "updated_at": updated_at,
    }


@dataclass
class Macro:
    """A named list of validated actions."""

    id: str
    name: str
    description: str = ""
    repeat_count: int = 1
    actions: list[dict[str, Any]] = field(default_factory=list)
    created_at: str = field(default_factory=utc_now_iso)
    updated_at: str = field(default_factory=utc_now_iso)

    @classmethod
    def create(
        cls,
        name: str,
        description: str = "",
        repeat_count: int = 1,
        actions: list[dict[str, Any]] | None = None,
    ) -> "Macro":
        data = {
            "id": new_macro_id(),
            "name": name,
            "description": description,
            "repeat_count": repeat_count,
            "actions": actions if actions is not None else [{"type": "stop", "params": {}}],
        }
        return cls.from_dict(data)

    @classmethod
    def from_dict(cls, data: Any) -> "Macro":
        clean = normalize_macro(data)
        return cls(
            id=clean["id"],
            name=clean["name"],
            description=clean["description"],
            repeat_count=clean["repeat_count"],
            actions=clean["actions"],
            created_at=clean["created_at"],
            updated_at=clean["updated_at"],
        )

    def to_dict(self) -> dict[str, Any]:
        return {
            "schema": SCHEMA,
            "id": self.id,
            "name": self.name,
            "description": self.description,
            "repeat_count": self.repeat_count,
            "actions": copy.deepcopy(self.actions),
            "created_at": self.created_at,
            "updated_at": self.updated_at,
        }

    def copy(self) -> "Macro":
        """Return a deep copy with a new ID."""
        data = self.to_dict()
        data["id"] = new_macro_id()
        data["created_at"] = utc_now_iso()
        data["updated_at"] = data["created_at"]
        return Macro.from_dict(data)

    @property
    def is_unlimited(self) -> bool:
        return self.repeat_count == 0


def _seconds_text(low: float, high: float) -> str:
    if abs(high - low) < 0.0005:
        return f"{low:.2f} s"
    return f"{low:.2f}–{high:.2f} s"


def action_label(action: dict[str, Any]) -> tuple[str, str]:
    """Return a (title, detail) pair for lists, logs and summaries."""
    action_type = action.get("type", "")
    params = action.get("params", {}) or {}
    if action_type == "key":
        key = params.get("key", "?")
        if params.get("mode") == "hold":
            low = float(params.get("duration_min", 0.5))
            high = float(params.get("duration_max", low))
            return "Hold key", f"[{key}] for {_seconds_text(low, high)}"
        return "Tap key", f"[{key}]"
    if action_type == "wait":
        low = float(params.get("min_seconds", 0.0))
        high = float(params.get("max_seconds", low))
        return "Wait", _seconds_text(low, high)
    if action_type == "mouse_click":
        button = params.get("button", "left")
        clicks = int(params.get("clicks", 1))
        return "Mouse click", f"{button} button ×{clicks} at cursor"
    if action_type == "repeat":
        return "Repeat next action", f"×{int(params.get('count', 2))}"
    if action_type == "image_condition":
        template = params.get("template", "?")
        threshold = float(params.get("threshold", 0.82)) * 100
        timeout = float(params.get("timeout_seconds", 5.0))
        found = "click match" if params.get("on_found") == "click" else "continue"
        missing = "skip next action" if params.get("on_not_found") == "skip_next" else "stop macro"
        return (
            f"Image condition · {template}",
            f"≥ {threshold:.0f}% within {timeout:g} s → {found}; if missing → {missing}",
        )
    if action_type == "stop":
        return "Stop macro", "Ends the run cleanly"
    return str(action_type), ""


def format_action_line(index: int, action: dict[str, Any]) -> str:
    title, detail = action_label(action)
    return f"{index + 1:02d}  {title}  —  {detail}" if detail else f"{index + 1:02d}  {title}"
