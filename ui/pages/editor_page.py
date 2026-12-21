"""Macro Editor page: macro library and action list editor."""

from __future__ import annotations

import copy
import re
from datetime import datetime
from typing import Any

from PySide6.QtCore import Qt
from PySide6.QtWidgets import (
    QAbstractItemView,
    QFileDialog,
    QGridLayout,
    QHBoxLayout,
    QLabel,
    QListWidget,
    QListWidgetItem,
    QMessageBox,
    QSizePolicy,
    QVBoxLayout,
)

from macro_engine.errors import MacroError, MacroValidationError
from macro_engine.models import Macro, action_label, format_action_line
from ui.dialogs import ActionDialog, import_template_interactive
from ui.pages.base import BasePage
from ui.widgets import (
    GlassCard,
    field_label,
    hline,
    hint_label,
    line_edit,
    make_button,
    number_spin,
)

_UNSET = object()


class EditorPage(BasePage):
    """Create, edit, duplicate, import and export macros."""

    def __init__(self, main: Any) -> None:
        super().__init__(main)
        self._actions: list[dict[str, Any]] = []
        self._current_id: str | None = None
        self._current_meta: Macro | None = None
        self._dirty = False
        self._loading = False
        self._refreshing = False
        self._editor_enabled = False

        root = QHBoxLayout(self)
        root.setContentsMargins(0, 0, 4, 8)
        root.setSpacing(14)

        # ============================================================ library
        library = GlassCard(padding=18)
        library.setMinimumWidth(300)
        lib_head = QHBoxLayout()
        lib_head.setContentsMargins(0, 0, 0, 0)
        lib_title = QLabel("Macro Library")
        lib_title.setObjectName("h2")
        lib_head.addWidget(lib_title)
        lib_head.addStretch(1)
        self.count_chip = QLabel("0 MACROS")
        self.count_chip.setObjectName("hintChip")
        lib_head.addWidget(self.count_chip)
        library.body.addLayout(lib_head)

        self.search_edit = line_edit("Search macros…")
        self.search_edit.setClearButtonEnabled(True)
        self.search_edit.textChanged.connect(self._on_search_changed)
        library.body.addWidget(self.search_edit)

        self.macro_list = QListWidget()
        self.macro_list.setWordWrap(True)
        self.macro_list.setSpacing(3)
        self.macro_list.setMinimumHeight(290)
        self.macro_list.setSizePolicy(QSizePolicy.Policy.Expanding, QSizePolicy.Policy.Expanding)
        self.macro_list.currentItemChanged.connect(self._on_selection_changed)
        library.body.addWidget(self.macro_list, 1)

        lib_buttons = QGridLayout()
        lib_buttons.setHorizontalSpacing(8)
        lib_buttons.setVerticalSpacing(8)
        self.btn_new = make_button("New", "primary", small=True)
        self.btn_new.clicked.connect(self._on_new)
        self.btn_duplicate = make_button("Duplicate", small=True)
        self.btn_duplicate.clicked.connect(self._on_duplicate)
        self.btn_delete = make_button("Delete", "danger", small=True)
        self.btn_delete.clicked.connect(self._on_delete)
        self.btn_import = make_button("Import JSON", small=True)
        self.btn_import.clicked.connect(self._on_import)
        self.btn_export = make_button("Export JSON", small=True)
        self.btn_export.clicked.connect(self._on_export)
        lib_buttons.addWidget(self.btn_new, 0, 0)
        lib_buttons.addWidget(self.btn_duplicate, 0, 1)
        lib_buttons.addWidget(self.btn_delete, 0, 2)
        lib_buttons.addWidget(self.btn_import, 1, 0)
        lib_buttons.addWidget(self.btn_export, 1, 1, 1, 2)
        lib_buttons.setColumnStretch(0, 1)
        lib_buttons.setColumnStretch(1, 1)
        lib_buttons.setColumnStretch(2, 1)
        library.body.addLayout(lib_buttons)
        library.body.addWidget(
            hint_label("Import accepts one macro or an exported macro pack. Export writes the selected macro as JSON.")
        )
        root.addWidget(library, 4)

        # ============================================================ editor
        editor = GlassCard(padding=18)
        editor_head = QHBoxLayout()
        editor_head.setContentsMargins(0, 0, 0, 0)
        self.heading = QLabel("Select a macro")
        self.heading.setObjectName("h2")
        editor_head.addWidget(self.heading, 1)
        self.dirty_chip = QLabel("UNSAVED")
        self.dirty_chip.setObjectName("hintChip")
        self.dirty_chip.hide()
        editor_head.addWidget(self.dirty_chip)
        editor.body.addLayout(editor_head)

        form = QGridLayout()
        form.setHorizontalSpacing(10)
        form.setVerticalSpacing(5)
        form.addWidget(field_label("Name"), 0, 0)
        self.name_edit = line_edit("Macro name")
        self.name_edit.setMaxLength(80)
        self.name_edit.textChanged.connect(self._on_meta_changed)
        form.addWidget(self.name_edit, 1, 0, 1, 2)
        form.addWidget(field_label("Description (optional)"), 2, 0)
        self.desc_edit = line_edit("What does this macro do?")
        self.desc_edit.setMaxLength(400)
        self.desc_edit.textChanged.connect(self._on_meta_changed)
        form.addWidget(self.desc_edit, 3, 0, 1, 2)
        repeat_row = QHBoxLayout()
        repeat_row.setSpacing(10)
        repeat_row.addWidget(field_label("Repeat count"))
        self.repeat_spin = number_spin(0, 100000, 1, step=1, decimals=0, minimum_width=96)
        self.repeat_spin.valueChanged.connect(self._on_meta_changed)
        repeat_row.addWidget(self.repeat_spin)
        repeat_row.addWidget(hint_label("0 = unlimited · 1 = run once", word_wrap=False))
        repeat_row.addStretch(1)
        form.addLayout(repeat_row, 4, 0, 1, 2)
        form.setColumnStretch(0, 1)
        form.setColumnStretch(1, 1)
        editor.body.addLayout(form)

        actions_head = QHBoxLayout()
        actions_head.setContentsMargins(0, 6, 0, 0)
        actions_title = QLabel("Actions")
        actions_title.setObjectName("h3")
        actions_head.addWidget(actions_title)
        actions_head.addStretch(1)
        self.action_count = QLabel("0 actions")
        self.action_count.setObjectName("fieldHint")
        actions_head.addWidget(self.action_count)
        editor.body.addLayout(actions_head)

        self.action_list = QListWidget()
        self.action_list.setWordWrap(True)
        self.action_list.setSpacing(2)
        self.action_list.setMinimumHeight(184)
        self.action_list.currentRowChanged.connect(self._update_action_buttons)
        self.action_list.itemDoubleClicked.connect(lambda _item: self._on_edit_action())
        editor.body.addWidget(self.action_list, 1)
        editor.body.addWidget(
            hint_label("Double-click an action to edit it. Repeat and 'Skip next action' apply to the action directly below them.")
        )

        action_buttons = QHBoxLayout()
        action_buttons.setSpacing(8)
        self.btn_add = make_button("Add Action", "primary", small=True)
        self.btn_add.clicked.connect(self._on_add_action)
        self.btn_edit = make_button("Edit", small=True)
        self.btn_edit.clicked.connect(self._on_edit_action)
        self.btn_remove = make_button("Remove", "danger", small=True)
        self.btn_remove.clicked.connect(self._on_remove_action)
        self.btn_up = make_button("Up", small=True, tooltip="Move the selected action up")
        self.btn_up.clicked.connect(lambda: self._move_action(-1))
        self.btn_down = make_button("Down", small=True, tooltip="Move the selected action down")
        self.btn_down.clicked.connect(lambda: self._move_action(1))
        for button in (self.btn_add, self.btn_edit, self.btn_remove, self.btn_up, self.btn_down):
            action_buttons.addWidget(button)
        action_buttons.addStretch(1)
        editor.body.addLayout(action_buttons)

        editor.body.addWidget(hline())

        footer = QHBoxLayout()
        footer.setSpacing(10)
        self.btn_save = make_button("Save Macro", "primary")
        self.btn_save.clicked.connect(self._on_save)
        self.btn_run = make_button("Run Macro")
        self.btn_run.setToolTip("Save this macro, then start it with the normal safety countdown.")
        self.btn_run.clicked.connect(self._on_run)
        self.btn_revert = make_button("Revert", "ghost")
        self.btn_revert.clicked.connect(self._on_revert)
        footer.addWidget(self.btn_save)
        footer.addWidget(self.btn_run)
        footer.addWidget(self.btn_revert)
        footer.addStretch(1)
        self.status_label = QLabel("")
        self.status_label.setObjectName("fieldHint")
        footer.addWidget(self.status_label)
        editor.body.addLayout(footer)
        root.addWidget(editor, 6)

        self._set_editor_enabled(False)
        self.refresh_library()
        if self.macro_list.count() > 0:
            self.macro_list.setCurrentRow(0)
        else:
            self._load_none()

    # ------------------------------------------------------------------ library
    def _format_macro_item(self, macro: Macro) -> str:
        repeat = "unlimited" if macro.repeat_count == 0 else f"{macro.repeat_count}×"
        count = len(macro.actions)
        return f"{macro.name}\n{count} action{'s' if count != 1 else ''}  ·  repeats {repeat}"

    def refresh_library(self, select_id: Any = _UNSET) -> None:
        wanted = self._current_id if select_id is _UNSET else select_id
        query = self.search_edit.text().strip().casefold()
        macros = self.cfg.macros.list_macros()
        self._refreshing = True
        self.macro_list.clear()
        select_row = -1
        shown = 0
        for macro in macros:
            haystack = f"{macro.name} {macro.description}".casefold()
            if query and query not in haystack:
                continue
            item = QListWidgetItem(self._format_macro_item(macro))
            item.setData(Qt.ItemDataRole.UserRole, macro.id)
            item.setToolTip(macro.description or macro.name)
            self.macro_list.addItem(item)
            if macro.id == wanted:
                select_row = self.macro_list.count() - 1
            shown += 1
        if select_row >= 0:
            self.macro_list.setCurrentRow(select_row)
        else:
            self.macro_list.setCurrentRow(-1)
            self.macro_list.clearSelection()
        self._refreshing = False
        if query:
            self.count_chip.setText(f"{shown} OF {len(macros)}")
        else:
            self.count_chip.setText(f"{len(macros)} MACRO{'S' if len(macros) != 1 else ''}")
        self._update_buttons_state()

    def _on_search_changed(self, *args: Any) -> None:
        self.refresh_library()

    def _on_selection_changed(self, current: QListWidgetItem | None, previous: QListWidgetItem | None) -> None:
        if self._refreshing:
            return
        if current is None:
            self._update_buttons_state()
            return
        macro_id = current.data(Qt.ItemDataRole.UserRole)
        if macro_id == self._current_id and self._editor_enabled:
            return
        if not self._confirm_discard("switch to another macro"):
            self._reselect_current()
            return
        self.load_macro(macro_id)

    def _reselect_current(self) -> None:
        self._refreshing = True
        self.macro_list.setCurrentRow(-1)
        self.macro_list.clearSelection()
        if self._current_id is not None:
            for row in range(self.macro_list.count()):
                if self.macro_list.item(row).data(Qt.ItemDataRole.UserRole) == self._current_id:
                    self.macro_list.setCurrentRow(row)
                    break
        self._refreshing = False

    # ------------------------------------------------------------------ loading
    def _set_editor_enabled(self, enabled: bool) -> None:
        self._editor_enabled = enabled
        for widget in (self.name_edit, self.desc_edit, self.repeat_spin, self.action_list, self.btn_add):
            widget.setEnabled(enabled)
        self._update_action_buttons()
        self._update_buttons_state()

    def _update_buttons_state(self) -> None:
        has_current = self._current_id is not None and self._editor_enabled
        self.btn_duplicate.setEnabled(has_current)
        self.btn_delete.setEnabled(has_current)
        self.btn_export.setEnabled(has_current or self._dirty)
        self.btn_save.setEnabled(self._editor_enabled)
        self.btn_run.setEnabled(self._editor_enabled)
        self.btn_revert.setEnabled(self._editor_enabled)

    def _load_none(self) -> None:
        self._loading = True
        self._current_id = None
        self._current_meta = None
        self._actions = []
        self.name_edit.clear()
        self.desc_edit.clear()
        self.repeat_spin.setValue(1)
        self._loading = False
        self._dirty = False
        self.dirty_chip.hide()
        self.status_label.setText("")
        self._reselect_current()
        self._set_editor_enabled(False)
        self._refresh_actions()
        total = len(self.cfg.macros.list_macros())
        self.heading.setText("Select a macro" if total else "No macros yet")
        if not total:
            self.status_label.setText("Click New to create your first macro.")

    def load_macro(self, macro_id: str) -> None:
        try:
            macro = self.cfg.macros.get(macro_id)
        except MacroError as exc:
            QMessageBox.warning(self, "Macro not found", str(exc))
            self._current_id = None
            self.refresh_library(select_id=None)
            self._load_none()
            return
        self._loading = True
        self._current_id = macro.id
        self._current_meta = macro
        self._actions = copy.deepcopy(macro.actions)
        self.name_edit.setText(macro.name)
        self.desc_edit.setText(macro.description)
        self.repeat_spin.setValue(macro.repeat_count)
        self._loading = False
        self._dirty = False
        self.dirty_chip.hide()
        self.status_label.setText("")
        self.heading.setText(macro.name)
        self._set_editor_enabled(True)
        self._refresh_actions()
        self._refreshing = True
        for row in range(self.macro_list.count()):
            if self.macro_list.item(row).data(Qt.ItemDataRole.UserRole) == macro.id:
                self.macro_list.setCurrentRow(row)
                break
        self._refreshing = False

    def _load_blank_new(self) -> None:
        self._loading = True
        self._current_id = None
        self._current_meta = None
        self._actions = []
        self.name_edit.setText("New Macro")
        self.desc_edit.setText("")
        self.repeat_spin.setValue(1)
        self._loading = False
        self._dirty = False
        self.dirty_chip.hide()
        self.status_label.setText("Add actions, then press Save Macro.")
        self.heading.setText("New macro")
        self._reselect_current()
        self._set_editor_enabled(True)
        self._refresh_actions()
        self.name_edit.setFocus()
        self.name_edit.selectAll()

    # ------------------------------------------------------------------ dirty state
    def _confirm_discard(self, action_text: str) -> bool:
        if not self._dirty:
            return True
        answer = QMessageBox.question(
            self,
            "Unsaved changes",
            f"You have unsaved changes to this macro. Discard them and {action_text}?",
            QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
            QMessageBox.StandardButton.No,
        )
        return answer == QMessageBox.StandardButton.Yes

    def _mark_dirty(self) -> None:
        if self._loading:
            return
        self._dirty = True
        self.dirty_chip.show()
        self.status_label.setText("")
        self._update_buttons_state()

    def _on_meta_changed(self, *args: Any) -> None:
        if self._loading:
            return
        self._mark_dirty()
        name = self.name_edit.text().strip()
        self.heading.setText(name or "Untitled macro")

    def has_unsaved_changes(self) -> bool:
        return self._dirty

    # ------------------------------------------------------------------ actions list
    def _refresh_actions(self, select_row: int | None = None) -> None:
        self.action_list.blockSignals(True)
        self.action_list.clear()
        for index, action in enumerate(self._actions):
            title, detail = action_label(action)
            full_line = f"{index + 1:02d}   {title}  —  {detail}" if detail else f"{index + 1:02d}   {title}"
            item = QListWidgetItem(f"{index + 1:02d}   {title}\n       {detail}" if detail else f"{index + 1:02d}   {title}")
            item.setSizeHint(item.sizeHint().__class__(0, 58 if len(full_line) <= 50 else 80))
            self.action_list.addItem(item)
        if select_row is not None and self._actions:
            self.action_list.setCurrentRow(max(0, min(len(self._actions) - 1, select_row)))
        self.action_list.blockSignals(False)
        count = len(self._actions)
        self.action_count.setText(f"{count} action{'s' if count != 1 else ''}")
        self._update_action_buttons()

    def _update_action_buttons(self, *args: Any) -> None:
        row = self.action_list.currentRow()
        count = len(self._actions)
        exists = row >= 0 and row < count
        can_edit = self._editor_enabled
        self.btn_edit.setEnabled(can_edit and exists)
        self.btn_remove.setEnabled(can_edit and exists)
        self.btn_up.setEnabled(can_edit and exists and row > 0)
        self.btn_down.setEnabled(can_edit and exists and row < count - 1)

    def _template_import(self) -> str | None:
        name = import_template_interactive(self, self.controller.detector)
        if name:
            self.main.log_event(f"Template imported: {name}", "info")
            self.status_label.setText(f"Template '{name}' added to the library.")
        return name

    def _on_add_action(self) -> None:
        if not self._editor_enabled:
            return
        dialog = ActionDialog(
            self,
            action=None,
            templates_provider=lambda: self.controller.detector.list_templates(),
            import_callback=self._template_import,
            defaults=self.cfg.settings,
            is_last=True,
        )
        if dialog.exec() != ActionDialog.DialogCode.Accepted:
            return
        action = dialog.result_action()
        if action is None:
            return
        self._actions.append(action)
        self._refresh_actions(select_row=len(self._actions) - 1)
        self._mark_dirty()

    def _on_edit_action(self) -> None:
        row = self.action_list.currentRow()
        if row < 0 or row >= len(self._actions) or not self._editor_enabled:
            return
        is_last = row == len(self._actions) - 1
        next_type = None if is_last else self._actions[row + 1].get("type")
        dialog = ActionDialog(
            self,
            action=self._actions[row],
            templates_provider=lambda: self.controller.detector.list_templates(),
            import_callback=self._template_import,
            defaults=self.cfg.settings,
            is_last=is_last,
            next_type=next_type,
        )
        if dialog.exec() != ActionDialog.DialogCode.Accepted:
            return
        action = dialog.result_action()
        if action is None:
            return
        self._actions[row] = action
        self._refresh_actions(select_row=row)
        self._mark_dirty()

    def _on_remove_action(self) -> None:
        row = self.action_list.currentRow()
        if row < 0 or row >= len(self._actions) or not self._editor_enabled:
            return
        del self._actions[row]
        self._refresh_actions(select_row=min(row, len(self._actions) - 1) if self._actions else None)
        self._mark_dirty()

    def _move_action(self, delta: int) -> None:
        row = self.action_list.currentRow()
        new_row = row + delta
        if row < 0 or new_row < 0 or new_row >= len(self._actions) or not self._editor_enabled:
            return
        self._actions[row], self._actions[new_row] = self._actions[new_row], self._actions[row]
        self._refresh_actions(select_row=new_row)
        self._mark_dirty()

    # ------------------------------------------------------------------ save / run
    def _collect_macro(self) -> Macro | None:
        if not self._editor_enabled:
            return None
        data: dict[str, Any] = {
            "name": self.name_edit.text(),
            "description": self.desc_edit.text(),
            "repeat_count": int(self.repeat_spin.value()),
            "actions": copy.deepcopy(self._actions),
        }
        if self._current_id is not None:
            data["id"] = self._current_id
            if self._current_meta is not None:
                data["created_at"] = self._current_meta.created_at
        try:
            macro = Macro.from_dict(data)
        except MacroValidationError as exc:
            QMessageBox.warning(self, "Check the macro", str(exc))
            return None
        for other in self.cfg.macros.list_macros():
            if other.id != macro.id and other.name.casefold() == macro.name.casefold():
                QMessageBox.warning(
                    self,
                    "Name already in use",
                    f"Another macro is already named '{other.name}'. Choose a different name.",
                )
                self.name_edit.setFocus()
                self.name_edit.selectAll()
                return None
        return macro

    def save_macro(self, *, quiet: bool = False) -> Macro | None:
        macro = self._collect_macro()
        if macro is None:
            return None
        try:
            saved = self.cfg.macros.save(macro)
        except Exception as exc:
            QMessageBox.warning(self, "Could not save the macro", str(exc))
            return None
        self._current_id = saved.id
        self._current_meta = saved
        self._actions = copy.deepcopy(saved.actions)
        self._dirty = False
        self.dirty_chip.hide()
        self.heading.setText(saved.name)
        self.action_count.setText(f"{len(saved.actions)} action{'s' if len(saved.actions) != 1 else ''}")
        self.refresh_library(select_id=saved.id)
        self.status_label.setText(f"Saved at {datetime.now().strftime('%H:%M:%S')}.")
        if not quiet:
            self.main.log_event(f"Macro saved: '{saved.name}' ({len(saved.actions)} actions).", "info")
        return saved

    def _on_save(self) -> None:
        self.save_macro()

    def _on_run(self) -> None:
        saved = self.save_macro()
        if saved is None:
            return
        if self.main.start_macro(saved):
            self.status_label.setText("Macro started.")

    def _on_revert(self) -> None:
        if self._current_id is not None:
            self.load_macro(self._current_id)
            self.status_label.setText("Changes reverted to the saved version.")
        elif self._editor_enabled:
            self._load_blank_new()

    # ------------------------------------------------------------------ library actions
    def _on_new(self) -> None:
        if not self._confirm_discard("start a new macro"):
            self._reselect_current()
            return
        self._load_blank_new()

    def _on_duplicate(self) -> None:
        if self._current_id is None:
            return
        if not self._confirm_discard("duplicate the saved version"):
            return
        try:
            copied = self.cfg.macros.duplicate(self._current_id)
        except Exception as exc:
            QMessageBox.warning(self, "Could not duplicate", str(exc))
            return
        self.main.log_event(f"Macro duplicated: '{copied.name}'.", "info")
        self._current_id = copied.id
        self.refresh_library(select_id=copied.id)
        self.load_macro(copied.id)
        self.status_label.setText(f"Duplicated as '{copied.name}'.")

    def _on_delete(self) -> None:
        if self._current_id is None:
            return
        name = self._current_meta.name if self._current_meta is not None else self.name_edit.text().strip()
        answer = QMessageBox.question(
            self,
            "Delete macro?",
            f"Delete '{name}'?\n\nThis cannot be undone. Exported copies are not affected.",
            QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
            QMessageBox.StandardButton.No,
        )
        if answer != QMessageBox.StandardButton.Yes:
            return
        deleted_id = self._current_id
        try:
            self.cfg.macros.delete(deleted_id)
        except Exception as exc:
            QMessageBox.warning(self, "Could not delete the macro", str(exc))
            return
        self.main.log_event(f"Macro deleted: '{name}'.", "info")
        self._current_id = None
        self._current_meta = None
        self._actions = []
        self._dirty = False
        self._loading = True
        self.name_edit.clear()
        self.desc_edit.clear()
        self._loading = False
        self.refresh_library(select_id=None)
        if self.macro_list.count() > 0:
            self.macro_list.setCurrentRow(0)
        else:
            self._load_none()

    def _on_import(self) -> None:
        path, _ = QFileDialog.getOpenFileName(self, "Import macro JSON", "", "JSON files (*.json);;All files (*)")
        if not path:
            return
        try:
            imported = self.cfg.macros.import_macros(path)
        except MacroError as exc:
            QMessageBox.warning(self, "Import failed", str(exc))
            return
        except Exception as exc:
            QMessageBox.warning(self, "Import failed", f"Could not import the file: {exc}")
            return
        if self._dirty:
            self._dirty = False
            self.dirty_chip.hide()
        self._current_id = imported[0].id
        self.search_edit.blockSignals(True)
        self.search_edit.clear()
        self.search_edit.blockSignals(False)
        self.refresh_library(select_id=imported[0].id)
        self.load_macro(imported[0].id)
        self.status_label.setText(f"Imported {len(imported)} macro{'s' if len(imported) != 1 else ''}.")
        self.main.log_event(f"Imported {len(imported)} macro(s) from '{path}'.", "info")

    def _on_export(self) -> None:
        if self._dirty and self._editor_enabled:
            saved = self.save_macro(quiet=True)
            if saved is None:
                return
        if self._current_id is None:
            QMessageBox.information(self, "Export macro", "Select a saved macro to export.")
            return
        safe_name = re.sub(r"[^A-Za-z0-9._-]+", "_", self.name_edit.text().strip() or "macro").strip("._") or "macro"
        path, _ = QFileDialog.getSaveFileName(self, "Export macro JSON", f"{safe_name}.json", "JSON files (*.json)")
        if not path:
            return
        if not path.lower().endswith(".json"):
            path += ".json"
        try:
            self.cfg.macros.export_macros([self._current_id], path)
        except Exception as exc:
            QMessageBox.warning(self, "Export failed", f"Could not export the macro: {exc}")
            return
        self.status_label.setText("Macro exported.")
        self.main.log_event(f"Macro exported to '{path}'.", "info")

    # ------------------------------------------------------------------ restore
    def reload_after_restore(self) -> None:
        self._dirty = False
        self.dirty_chip.hide()
        self._current_id = None
        self._current_meta = None
        self._actions = []
        self.search_edit.blockSignals(True)
        self.search_edit.clear()
        self.search_edit.blockSignals(False)
        self.refresh_library(select_id=None)
        if self.macro_list.count() > 0:
            self.macro_list.setCurrentRow(0)
        else:
            self._load_none()

    def apply_engine_state(self, state: str) -> None:
        # Running is allowed from the editor; MainWindow explains if a macro is already active.
        self._update_buttons_state()
