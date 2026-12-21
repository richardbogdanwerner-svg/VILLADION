"""Settings page: hotkeys, automation limits, appearance, logging and backups."""

from __future__ import annotations

import copy
from pathlib import Path
from typing import Any

from PySide6.QtCore import Qt
from PySide6.QtWidgets import (
    QComboBox,
    QFileDialog,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QMessageBox,
    QVBoxLayout,
    QWidget,
)

from config.defaults import LOG_LEVELS, sanitize_settings
from ui.dialogs import style_combo
from ui.pages.base import BasePage
from ui.theme import THEMES
from ui.widgets import (
    GlassCard,
    HotkeyEdit,
    ToggleSwitch,
    field_label,
    hint_label,
    line_edit,
    make_button,
    number_spin,
    repolish,
)
from utils.hotkeys import display_hotkey

_HOTKEY_SLOTS = (
    ("emergency_stop", "Emergency stop", "Stops a macro at once. Works while another application has focus."),
    ("stop_macro", "Stop macro", "Stops the current macro cleanly. Does nothing when no macro runs."),
    ("pause_resume", "Pause / Resume", "Freezes or continues delays and automation. Does not start a stopped macro."),
)


class SettingsPage(BasePage):
    """Edit and persist all application settings."""

    def __init__(self, main: Any) -> None:
        super().__init__(main)
        self._loading = False
        self._dirty = False

        root = QVBoxLayout(self)
        root.setContentsMargins(0, 0, 4, 8)
        root.setSpacing(14)

        columns = QHBoxLayout()
        columns.setSpacing(14)
        left_col = QVBoxLayout()
        left_col.setSpacing(14)
        right_col = QVBoxLayout()
        right_col.setSpacing(14)

        # ============================================================ hotkeys
        hotkey_card = GlassCard(padding=18)
        hk_title = QLabel("Global Hotkeys")
        hk_title.setObjectName("h2")
        hotkey_card.body.addWidget(hk_title)
        self.hotkey_status = QLabel("")
        self.hotkey_status.setObjectName("fieldHint")
        self.hotkey_status.setWordWrap(True)
        hotkey_card.body.addWidget(self.hotkey_status)
        self.hotkey_edits: dict[str, HotkeyEdit] = {}
        for slot, label_text, description in _HOTKEY_SLOTS:
            edit = HotkeyEdit(self.cfg.settings["hotkeys"][slot])
            edit.changed.connect(self._mark_dirty)
            self.hotkey_edits[slot] = edit
            row = QHBoxLayout()
            row.setSpacing(10)
            label = field_label(label_text)
            label.setMinimumWidth(112)
            row.addWidget(label)
            row.addWidget(edit, 1)
            hotkey_card.body.addLayout(row)
            hotkey_card.body.addWidget(hint_label(description))
        hotkey_card.body.addWidget(
            hint_label("Hotkeys work while VILLADION is in the background. Only F1–F12, Pause and Scroll Lock are allowed. There is no global start hotkey by design.")
        )
        left_col.addWidget(hotkey_card)

        # ============================================================ automation & safety
        safety_card = GlassCard(padding=18)
        safety_title = QLabel("Automation & Safety")
        safety_title.setObjectName("h2")
        safety_card.body.addWidget(safety_title)

        def inline_field(title: str, widget: QWidget, hint: str) -> None:
            row = QHBoxLayout()
            row.setSpacing(12)
            label = field_label(title)
            label.setMinimumWidth(180)
            row.addWidget(label)
            row.addWidget(widget)
            row.addStretch(1)
            safety_card.body.addLayout(row)
            safety_card.body.addWidget(hint_label(hint))

        self.min_interval = number_spin(0, 5000, 120, step=10, decimals=0, suffix=" ms", minimum_width=110)
        self.min_interval.valueChanged.connect(self._mark_dirty)
        inline_field(
            "Minimum input interval",
            self.min_interval,
            "The shortest time between two key or mouse inputs. A higher value is safer and slower.",
        )
        self.max_cpm = number_spin(0, 3600, 30, step=1, decimals=0, suffix=" / min", minimum_width=110)
        self.max_cpm.valueChanged.connect(self._mark_dirty)
        inline_field(
            "Maximum cycles per minute",
            self.max_cpm,
            "Limits how often a macro loop can repeat. 0 means no cycle limit. 30–60 is a calm starting point.",
        )
        self.countdown = number_spin(0, 10, 3, step=1, decimals=0, suffix=" s", minimum_width=110)
        self.countdown.valueChanged.connect(self._mark_dirty)
        inline_field(
            "Start countdown",
            self.countdown,
            "Time between Start and the first input so you can switch to the game window. The macro is starting, not running, during this time.",
        )

        focus_row = QHBoxLayout()
        focus_row.setSpacing(10)
        self.focus_toggle = ToggleSwitch()
        self.focus_toggle.toggled.connect(self._mark_dirty)
        focus_row.addWidget(self.focus_toggle)
        focus_text = QVBoxLayout()
        focus_text.setSpacing(1)
        focus_text.addWidget(field_label("Pause when the game window loses focus"))
        focus_text.addWidget(hint_label("Windows only. Input pauses if the foreground window title does not contain the target text. Press Resume after you return to the game."))
        focus_row.addLayout(focus_text, 1)
        safety_card.body.addLayout(focus_row)

        target_row = QHBoxLayout()
        target_row.setSpacing(12)
        target_label = field_label("Target window title")
        target_label.setMinimumWidth(180)
        target_row.addWidget(target_label)
        self.target_edit = line_edit("Roblox")
        self.target_edit.setMaxLength(80)
        self.target_edit.textChanged.connect(self._mark_dirty)
        target_row.addWidget(self.target_edit, 1)
        safety_card.body.addLayout(target_row)
        safety_card.body.addWidget(hint_label("Text must appear in the window title. For example: Roblox. Leave empty to turn the title check off."))

        self.poll_interval = number_spin(50, 5000, 250, step=50, decimals=0, suffix=" ms", minimum_width=110)
        self.poll_interval.valueChanged.connect(self._mark_dirty)
        inline_field(
            "Detection poll interval",
            self.poll_interval,
            "How long an Image condition waits between two screenshots. 250 ms is responsive and light on the CPU.",
        )
        left_col.addWidget(safety_card)
        left_col.addStretch(1)

        # ============================================================ appearance & startup
        appearance_card = GlassCard(padding=18)
        appearance_title = QLabel("Appearance & Startup")
        appearance_title.setObjectName("h2")
        appearance_card.body.addWidget(appearance_title)

        theme_row = QHBoxLayout()
        theme_row.setSpacing(12)
        theme_label = field_label("UI theme")
        theme_label.setMinimumWidth(180)
        theme_row.addWidget(theme_label)
        self.theme_combo = style_combo(QComboBox())
        for name, theme in THEMES.items():
            self.theme_combo.addItem(theme["label"], name)
        self.theme_combo.currentIndexChanged.connect(self._mark_dirty)
        theme_row.addWidget(self.theme_combo, 1)
        appearance_card.body.addLayout(theme_row)
        appearance_card.body.addWidget(hint_label("All themes are dark. Deep Navy is the default. Save Settings applies a theme at once."))

        def toggle_row(title: str, hint: str) -> ToggleSwitch:
            row = QHBoxLayout()
            row.setSpacing(10)
            toggle = ToggleSwitch()
            toggle.toggled.connect(self._mark_dirty)
            row.addWidget(toggle, 0, )
            text_col = QVBoxLayout()
            text_col.setSpacing(1)
            text_col.addWidget(field_label(title))
            text_col.addWidget(hint_label(hint))
            row.addLayout(text_col, 1)
            appearance_card.body.addLayout(row)
            return toggle

        self.transitions_toggle = toggle_row("Smooth page transitions", "Fade each page in when you change pages. Turn off to save a little CPU on very slow systems.")
        self.keep_last_toggle = toggle_row("Reopen the last page on launch", "The app remembers the page you used last time.")
        self.backup_launch_toggle = toggle_row("Create a backup when the app starts", "A zip copy of settings, macros, statistics and templates. The newest 10 backups are kept.")
        self.backup_exit_toggle = toggle_row("Create a backup when the app exits", "Runs after a normal close. If a macro is running, it is stopped first.")
        right_col.addWidget(appearance_card)

        # ============================================================ logging
        logging_card = GlassCard(padding=18)
        logging_title = QLabel("Logging")
        logging_title.setObjectName("h2")
        logging_card.body.addWidget(logging_title)

        level_row = QHBoxLayout()
        level_row.setSpacing(12)
        level_label = field_label("Log level")
        level_label.setMinimumWidth(180)
        level_row.addWidget(level_label)
        self.log_level_combo = style_combo(QComboBox())
        for level in LOG_LEVELS:
            self.log_level_combo.addItem(level, level)
        self.log_level_combo.currentIndexChanged.connect(self._mark_dirty)
        level_row.addWidget(self.log_level_combo, 1)
        logging_card.body.addLayout(level_row)
        logging_card.body.addWidget(hint_label("DEBUG writes the most detail. INFO is the recommended default. Higher levels write less to the file."))

        self.log_file_toggle = toggle_row("Write a log file", "Rotating file logs/villadion.log inside the data folder. The execution log in the app always works.")
        self.verbose_toggle = toggle_row("Log individual actions", "Record each tap, click, wait and image check in the log. Turn off for a shorter, quieter log.")

        size_row = QHBoxLayout()
        size_row.setSpacing(12)
        size_label = field_label("Maximum log file size")
        size_label.setMinimumWidth(180)
        size_row.addWidget(size_label)
        self.max_file_mb = number_spin(1, 50, 2, step=1, decimals=0, suffix=" MB", minimum_width=100)
        self.max_file_mb.valueChanged.connect(self._mark_dirty)
        size_row.addWidget(self.max_file_mb)
        size_row.addStretch(1)
        logging_card.body.addLayout(size_row)

        keep_row = QHBoxLayout()
        keep_row.setSpacing(12)
        keep_label = field_label("Old log files to keep")
        keep_label.setMinimumWidth(180)
        keep_row.addWidget(keep_label)
        self.backup_count = number_spin(1, 20, 3, step=1, decimals=0, minimum_width=100)
        self.backup_count.valueChanged.connect(self._mark_dirty)
        keep_row.addWidget(self.backup_count)
        keep_row.addStretch(1)
        logging_card.body.addLayout(keep_row)
        logging_card.body.addWidget(hint_label("When a log file reaches the size limit, it is rotated and the oldest file is removed."))
        right_col.addWidget(logging_card)

        # ============================================================ backups
        backup_card = GlassCard(padding=18)
        backup_title = QLabel("Configuration Backup")
        backup_title.setObjectName("h2")
        backup_card.body.addWidget(backup_title)
        backup_card.body.addWidget(field_label("Data folder"))
        self.data_path_label = QLabel("")
        self.data_path_label.setObjectName("monoValue")
        self.data_path_label.setWordWrap(True)
        self.data_path_label.setTextInteractionFlags(Qt.TextInteractionFlag.TextSelectableByMouse)
        backup_card.body.addWidget(self.data_path_label)

        backup_buttons = QHBoxLayout()
        backup_buttons.setSpacing(8)
        self.btn_backup = make_button("Create Backup Now", "primary")
        self.btn_backup.clicked.connect(self._on_backup)
        self.btn_restore = make_button("Restore Backup…", "danger")
        self.btn_restore.clicked.connect(self._on_restore)
        backup_buttons.addWidget(self.btn_backup)
        backup_buttons.addWidget(self.btn_restore)
        backup_buttons.addStretch(1)
        backup_card.body.addLayout(backup_buttons)

        folder_buttons = QHBoxLayout()
        folder_buttons.setSpacing(8)
        open_data = make_button("Open Data Folder", "ghost", small=True)
        open_data.clicked.connect(lambda: self.main.open_path(self.cfg.data_dir))
        open_logs = make_button("Open Logs Folder", "ghost", small=True)
        open_logs.clicked.connect(lambda: self.main.open_path(self.cfg.logs_dir))
        open_backups = make_button("Open Backups Folder", "ghost", small=True)
        open_backups.clicked.connect(lambda: self.main.open_path(self.cfg.backups_dir))
        folder_buttons.addWidget(open_data)
        folder_buttons.addWidget(open_logs)
        folder_buttons.addWidget(open_backups)
        folder_buttons.addStretch(1)
        backup_card.body.addLayout(folder_buttons)

        self.backup_status = QLabel("")
        self.backup_status.setObjectName("fieldHint")
        self.backup_status.setWordWrap(True)
        backup_card.body.addWidget(self.backup_status)
        backup_card.body.addWidget(
            hint_label("A backup is one zip file with settings.json, stats.json, the macros folder and the templates folder. The newest 10 backups are kept. Restore validates the archive, creates a pre-restore backup, then replaces your data.")
        )
        right_col.addWidget(backup_card)
        right_col.addStretch(1)

        columns.addLayout(left_col, 1)
        columns.addLayout(right_col, 1)
        root.addLayout(columns)

        # ============================================================ save bar (kept at the top, outside the scroll flow below)
        bar = QHBoxLayout()
        bar.setSpacing(10)
        self.btn_save = make_button("Save Settings", "primary")
        self.btn_save.clicked.connect(self._on_save)
        self.btn_revert = make_button("Revert", "ghost")
        self.btn_revert.clicked.connect(self._on_revert)
        bar.addWidget(self.btn_save)
        bar.addWidget(self.btn_revert)
        bar.addStretch(1)
        self.dirty_label = QLabel("No unsaved changes")
        self.dirty_label.setObjectName("fieldHint")
        bar.addWidget(self.dirty_label)
        root.insertLayout(0, bar)
        root.setSpacing(14)

        self.load_from_settings()

    # ------------------------------------------------------------------ lifecycle
    def showEvent(self, event) -> None:  # noqa: N802
        super().showEvent(event)
        if not self._dirty:
            self.load_from_settings()

    def on_show(self) -> None:
        if not self._dirty:
            self.load_from_settings()

    def load_from_settings(self) -> None:
        self._loading = True
        settings = self.cfg.settings
        for slot, _, _ in _HOTKEY_SLOTS:
            self.hotkey_edits[slot].set_value(settings["hotkeys"][slot])
        automation = settings["automation"]
        self.min_interval.setValue(int(automation["min_input_interval_ms"]))
        self.max_cpm.setValue(int(automation["max_cycles_per_minute"]))
        self.poll_interval.setValue(int(automation["detection_poll_interval_ms"]))
        safety = settings["safety"]
        self.countdown.setValue(int(safety["start_countdown_seconds"]))
        self.focus_toggle.set_value(bool(safety["pause_on_focus_loss"]))
        self.target_edit.setText(str(safety["target_window_title"]))
        self.theme_combo.setCurrentIndex(max(0, self.theme_combo.findData(settings["theme"])))
        startup = settings["startup"]
        self.transitions_toggle.set_value(bool(settings["ui"]["page_transitions"]))
        self.keep_last_toggle.set_value(bool(startup["keep_last_page"]))
        self.backup_launch_toggle.set_value(bool(startup["backup_on_launch"]))
        self.backup_exit_toggle.set_value(bool(startup["backup_on_exit"]))
        logging_cfg = settings["logging"]
        self.log_level_combo.setCurrentIndex(max(0, self.log_level_combo.findData(logging_cfg["level"])))
        self.log_file_toggle.set_value(bool(logging_cfg["file_logging"]))
        self.verbose_toggle.set_value(bool(logging_cfg["verbose_actions"]))
        self.max_file_mb.setValue(int(logging_cfg["max_file_mb"]))
        self.backup_count.setValue(int(logging_cfg["backup_count"]))
        self.data_path_label.setText(str(self.cfg.data_dir))
        self.data_path_label.setToolTip(str(self.cfg.data_dir))
        self._loading = False
        self._dirty = False
        self.dirty_label.setText("No unsaved changes")
        self.backup_status.setText("")

    def _mark_dirty(self, *args: Any) -> None:
        if self._loading:
            return
        self._dirty = True
        self.dirty_label.setText("Unsaved changes — press Save Settings to apply them.")

    def set_hotkey_status(self, ok: bool, message: str) -> None:
        if ok:
            hotkeys = self.cfg.settings["hotkeys"]
            self.hotkey_status.setText(
                "Global hotkeys are active: "
                f"{display_hotkey(hotkeys['emergency_stop'])} emergency stop · "
                f"{display_hotkey(hotkeys['stop_macro'])} stop · "
                f"{display_hotkey(hotkeys['pause_resume'])} pause / resume."
            )
            self.hotkey_status.setObjectName("fieldHint")
        else:
            text = message or "Global hotkeys could not be registered on this system."
            self.hotkey_status.setText(f"{text} Use the buttons inside the app instead.")
            self.hotkey_status.setObjectName("errorChip")
        self.hotkey_status.setWordWrap(True)
        repolish(self.hotkey_status)

    # ------------------------------------------------------------------ collect / save
    def _collect_settings(self) -> dict[str, Any] | None:
        hotkey_values = {slot: self.hotkey_edits[slot].value() for slot, _, _ in _HOTKEY_SLOTS}
        if len(set(hotkey_values.values())) != len(hotkey_values):
            QMessageBox.warning(
                self,
                "Hotkeys must be different",
                "Two global hotkeys use the same key. Choose a different key for each action.",
            )
            return None
        new_settings = copy.deepcopy(self.cfg.settings)
        new_settings["hotkeys"] = hotkey_values
        new_settings["theme"] = self.theme_combo.currentData() or "navy"
        new_settings["ui"]["page_transitions"] = bool(self.transitions_toggle.value())
        new_settings["automation"] = {
            "min_input_interval_ms": int(self.min_interval.value()),
            "max_cycles_per_minute": int(self.max_cpm.value()),
            "detection_poll_interval_ms": int(self.poll_interval.value()),
        }
        new_settings["safety"] = {
            "start_countdown_seconds": int(self.countdown.value()),
            "pause_on_focus_loss": bool(self.focus_toggle.value()),
            "target_window_title": self.target_edit.text().strip()[:80],
        }
        new_settings["logging"] = {
            "level": self.log_level_combo.currentData() or "INFO",
            "file_logging": bool(self.log_file_toggle.value()),
            "max_file_mb": int(self.max_file_mb.value()),
            "backup_count": int(self.backup_count.value()),
            "verbose_actions": bool(self.verbose_toggle.value()),
        }
        new_settings["startup"] = {
            "backup_on_launch": bool(self.backup_launch_toggle.value()),
            "backup_on_exit": bool(self.backup_exit_toggle.value()),
            "keep_last_page": bool(self.keep_last_toggle.value()),
        }
        return sanitize_settings(new_settings)

    def _on_save(self) -> None:
        settings = self._collect_settings()
        if settings is None:
            return
        try:
            self.cfg.save_settings(settings)
        except Exception as exc:
            QMessageBox.warning(self, "Could not save settings", f"Settings could not be written to disk:\n{exc}")
            return
        self.main.apply_runtime_settings(hotkeys_changed=True)
        self.load_from_settings()
        self.dirty_label.setText("Settings saved.")
        self.backup_status.setText("Settings saved and applied.")

    def _on_revert(self) -> None:
        self.load_from_settings()
        self.backup_status.setText("Reverted to the saved settings.")

    # ------------------------------------------------------------------ backups
    def _on_backup(self) -> None:
        try:
            path = self.cfg.create_backup("manual")
        except Exception as exc:
            QMessageBox.warning(self, "Backup failed", f"Could not create the backup:\n{exc}")
            self.backup_status.setText("Backup failed.")
            return
        self.backup_status.setText(f"Backup created: {path.name}")
        self.main.log_event(f"Manual backup created: {path.name}", "success")

    def _on_restore(self) -> None:
        if self.controller.is_active:
            QMessageBox.information(
                self,
                "Macro is running",
                "Stop the running macro before you restore a backup. Settings and macros cannot be replaced during a run.",
            )
            return
        start_dir = str(self.cfg.backups_dir)
        path, _ = QFileDialog.getOpenFileName(
            self,
            "Restore VILLADION backup",
            start_dir,
            "VILLADION backups (*.zip);;All files (*)",
        )
        if not path:
            return
        answer = QMessageBox.question(
            self,
            "Restore backup?",
            "Restore this backup?\n\nYour current settings, macros, templates and statistics are replaced. "
            "A pre-restore backup is created first, so you can undo this.",
            QMessageBox.StandardButton.Yes | QMessageBox.StandardButton.No,
            QMessageBox.StandardButton.No,
        )
        if answer != QMessageBox.StandardButton.Yes:
            return
        try:
            self.cfg.restore_backup(path)
        except Exception as exc:
            QMessageBox.warning(self, "Restore failed", f"The backup was not restored:\n{exc}")
            self.backup_status.setText("Restore failed. Your data was not changed.")
            return
        self.main.reload_after_restore()
        self.backup_status.setText(f"Restored from {Path(path).name}. A pre-restore backup was saved first.")
        self.main.log_event(f"Backup restored from '{Path(path).name}'.", "success")
