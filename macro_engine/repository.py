"""JSON storage for the macro library."""

from __future__ import annotations

import json
import logging
import re
from pathlib import Path
from typing import Any

from config.defaults import make_default_macros, utc_now_iso
from macro_engine.errors import MacroImportError, MacroNotFoundError, MacroValidationError
from macro_engine.models import Macro
from utils.io import atomic_write_json, read_json

log = logging.getLogger("villadion.repository")
_MAX_IMPORT_BYTES = 2 * 1024 * 1024


class MacroRepository:
    """Store each macro as ``<id>.json`` inside the macros folder."""

    def __init__(self, macros_dir: str | Path, *, seed: bool = False) -> None:
        self.directory = Path(macros_dir)
        self.directory.mkdir(parents=True, exist_ok=True)
        self._seed_marker = self.directory / ".seeded"
        if seed:
            self.ensure_seeded()

    # ------------------------------------------------------------------ seeding
    def ensure_seeded(self) -> None:
        if self._seed_marker.exists():
            return
        has_files = any(self._macro_files())
        if not has_files:
            for data in make_default_macros():
                try:
                    self.save(Macro.from_dict(data))
                except Exception:
                    log.exception("Could not save starter macro")
        try:
            self._seed_marker.write_text("seeded\n", encoding="utf-8")
        except OSError:
            log.warning("Could not write macro seed marker")

    def _macro_files(self) -> list[Path]:
        return [p for p in self.directory.glob("*.json") if not p.name.startswith(".")]

    # ------------------------------------------------------------------ reading
    def list_macros(self) -> list[Macro]:
        macros: list[Macro] = []
        for path in self._macro_files():
            try:
                macros.append(Macro.from_dict(read_json(path)))
            except Exception as exc:
                log.warning("Skipping invalid macro file %s: %s", path.name, exc)
        macros.sort(key=lambda m: m.name.casefold())
        return macros

    def get(self, macro_id: str) -> Macro:
        path = self._path_for(macro_id)
        if not path.exists():
            raise MacroNotFoundError(f"Macro '{macro_id}' was not found.")
        return Macro.from_dict(read_json(path))

    def _path_for(self, macro_id: str) -> Path:
        if not re.match(r"^[A-Za-z0-9_-]{1,64}$", macro_id or ""):
            raise MacroNotFoundError("Invalid macro ID.")
        return self.directory / f"{macro_id}.json"

    # ------------------------------------------------------------------ writing
    def save(self, macro: Macro) -> Macro:
        """Validate, store and return the macro with a fresh ``updated_at``."""
        data = macro.to_dict()
        data["updated_at"] = utc_now_iso()
        clean = Macro.from_dict(data)
        path = self._path_for(clean.id)
        atomic_write_json(path, clean.to_dict())
        return clean

    def delete(self, macro_id: str) -> None:
        path = self._path_for(macro_id)
        if not path.exists():
            raise MacroNotFoundError(f"Macro '{macro_id}' was not found.")
        path.unlink()

    def _unique_name(self, wanted: str, ignore_id: str | None = None) -> str:
        existing = {m.name.casefold() for m in self.list_macros() if m.id != ignore_id}
        if wanted.casefold() not in existing:
            return wanted
        base = f"{wanted} (copy)"
        candidate = base
        counter = 2
        while candidate.casefold() in existing:
            candidate = f"{base} {counter}"
            counter += 1
        return candidate[:80]

    def duplicate(self, macro_id: str) -> Macro:
        original = self.get(macro_id)
        copied = original.copy()
        copied.name = self._unique_name(original.name)
        return self.save(copied)

    # ------------------------------------------------------------------ import / export
    def export_macros(self, macro_ids: list[str], path: str | Path) -> Path:
        macros = [self.get(macro_id) for macro_id in macro_ids]
        payload = {
            "schema": "villadion-macro-export/v1",
            "exported_at": utc_now_iso(),
            "macros": [m.to_dict() for m in macros],
        }
        atomic_write_json(Path(path), payload)
        return Path(path)

    def import_macros(self, path: str | Path) -> list[Macro]:
        source = Path(path)
        try:
            if source.stat().st_size > _MAX_IMPORT_BYTES:
                raise MacroImportError("The file is too large to be a macro file.")
            raw = json.loads(source.read_text(encoding="utf-8-sig"))
        except MacroImportError:
            raise
        except Exception as exc:
            raise MacroImportError(f"Could not read the macro file: {exc}") from None

        if isinstance(raw, list):
            items = raw
        elif isinstance(raw, dict) and isinstance(raw.get("macros"), list):
            items = raw["macros"]
        elif isinstance(raw, dict) and isinstance(raw.get("macro"), dict):
            items = [raw["macro"]]
        elif isinstance(raw, dict) and "actions" in raw:
            items = [raw]
        else:
            raise MacroImportError("The file does not contain a VILLADION macro or export.")

        imported: list[Macro] = []
        for index, item in enumerate(items, start=1):
            try:
                clean = Macro.from_dict(item)
            except MacroValidationError as exc:
                raise MacroImportError(f"Macro {index} is invalid: {exc}") from None
            wanted = clean.name
            if len(wanted) > 70:
                wanted = wanted[:70].rstrip()
            clean = clean.copy()
            clean.name = self._unique_name(wanted)
            imported.append(self.save(clean))
        if not imported:
            raise MacroImportError("The file contains no macros.")
        return imported
