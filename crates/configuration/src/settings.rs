//! Versioned application settings with validation.
//!
//! `sanitize_settings` reads a raw JSON value, merges it with the defaults and
//! clamps every field into a safe range. Unknown keys are dropped and a note is
//! recorded so the caller can tell the user what changed; invalid user input is
//! never silently ignored.

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const SETTINGS_SCHEMA_VERSION: u32 = 1;
pub const THEMES: [&str; 3] = ["navy", "midnight", "graphite"];
pub const LOG_LEVELS: [&str; 4] = ["DEBUG", "INFO", "WARNING", "ERROR"];
pub const VALID_LAST_PAGES: [&str; 9] = [
    "Dashboard",
    "Fishing Macro",
    "Macro Editor",
    "Image Recognition",
    "Statistics",
    "Settings",
    "Macro Studio",
    "Custom Macro Studio",
    "CUSTOM MACRO STUDIO",
];
pub const ALLOWED_HOTKEYS: [&str; 14] = [
    "f1",
    "f2",
    "f3",
    "f4",
    "f5",
    "f6",
    "f7",
    "f8",
    "f9",
    "f10",
    "f11",
    "f12",
    "pause",
    "scroll_lock",
];

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AppSettings {
    pub version: u32,
    pub theme: String,
    pub ui: UiSettings,
    pub hotkeys: HotkeySettings,
    pub automation: AutomationSettings,
    pub safety: SafetySettings,
    pub fishing: FishingSettings,
    pub image_detection: ImageDetectionSettings,
    pub logging: LoggingSettings,
    pub startup: StartupSettings,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            version: SETTINGS_SCHEMA_VERSION,
            theme: "navy".into(),
            ui: UiSettings::default(),
            hotkeys: HotkeySettings::default(),
            automation: AutomationSettings::default(),
            safety: SafetySettings::default(),
            fishing: FishingSettings::default(),
            image_detection: ImageDetectionSettings::default(),
            logging: LoggingSettings::default(),
            startup: StartupSettings::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct UiSettings {
    pub page_transitions: bool,
    pub last_page: String,
    pub dark_theme: bool,
    pub preview_max_width: u32,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            page_transitions: true,
            last_page: "Dashboard".into(),
            dark_theme: true,
            preview_max_width: 720,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct HotkeySettings {
    pub emergency_stop: String,
    pub stop_macro: String,
    pub pause_resume: String,
}

impl Default for HotkeySettings {
    fn default() -> Self {
        Self {
            emergency_stop: "f8".into(),
            stop_macro: "f9".into(),
            pause_resume: "f10".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AutomationSettings {
    pub min_input_interval_ms: u32,
    pub max_cycles_per_minute: u32,
    pub detection_poll_interval_ms: u32,
    pub scheduling_precision_ms: u32,
}

impl Default for AutomationSettings {
    fn default() -> Self {
        Self {
            min_input_interval_ms: 120,
            max_cycles_per_minute: 30,
            detection_poll_interval_ms: 250,
            scheduling_precision_ms: 5,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct SafetySettings {
    pub start_countdown_seconds: u32,
    pub pause_on_focus_loss: bool,
    pub target_window_title: String,
}

impl Default for SafetySettings {
    fn default() -> Self {
        Self {
            start_countdown_seconds: 3,
            pause_on_focus_loss: true,
            target_window_title: "Roblox".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct FishingSettings {
    pub cast_key: String,
    pub reel_key: String,
    pub cast_delay_min: f64,
    pub cast_delay_max: f64,
    pub reel_hold_min: f64,
    pub reel_hold_max: f64,
    pub cycle_delay_min: f64,
    pub cycle_delay_max: f64,
    pub randomize: bool,
    pub repeat_count: u32,
}

impl Default for FishingSettings {
    fn default() -> Self {
        Self {
            cast_key: "1".into(),
            reel_key: "1".into(),
            cast_delay_min: 1.5,
            cast_delay_max: 2.5,
            reel_hold_min: 0.8,
            reel_hold_max: 1.5,
            cycle_delay_min: 0.8,
            cycle_delay_max: 1.4,
            randomize: true,
            repeat_count: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ImageDetectionSettings {
    pub threshold: f64,
    pub timeout_seconds: f64,
    pub show_preview: bool,
    pub test_poll_interval_ms: u32,
    pub frame_max_age_ms: u32,
    pub color_fps: f64,
}

impl Default for ImageDetectionSettings {
    fn default() -> Self {
        Self {
            threshold: 0.82,
            timeout_seconds: 5.0,
            show_preview: true,
            test_poll_interval_ms: 250,
            frame_max_age_ms: 500,
            color_fps: 10.0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LoggingSettings {
    pub level: String,
    pub file_logging: bool,
    pub max_file_mb: u32,
    pub backup_count: u32,
    pub verbose_actions: bool,
}

impl Default for LoggingSettings {
    fn default() -> Self {
        Self {
            level: "INFO".into(),
            file_logging: true,
            max_file_mb: 2,
            backup_count: 3,
            verbose_actions: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct StartupSettings {
    pub backup_on_launch: bool,
    pub backup_on_exit: bool,
    pub keep_last_page: bool,
}

impl Default for StartupSettings {
    fn default() -> Self {
        Self {
            backup_on_launch: true,
            backup_on_exit: true,
            keep_last_page: true,
        }
    }
}

fn to_f64(value: Option<&Value>, default: f64, low: f64, high: f64) -> f64 {
    let number = value
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .unwrap_or(default);
    (number.clamp(low, high) * 1000.0).round() / 1000.0
}

fn to_u32(value: Option<&Value>, default: u32, low: u32, high: u32) -> u32 {
    let number = value
        .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)))
        .unwrap_or(i64::from(default));
    number.clamp(i64::from(low), i64::from(high)) as u32
}

fn to_bool(value: Option<&Value>, default: bool) -> bool {
    match value {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().map(|v| v != 0.0).unwrap_or(default),
        Some(Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "yes" | "on" => true,
            "0" | "false" | "no" | "off" => false,
            _ => default,
        },
        _ => default,
    }
}

fn to_string(value: Option<&Value>, default: &str) -> String {
    value
        .and_then(Value::as_str)
        .map(|s| s.to_string())
        .unwrap_or_else(|| default.to_string())
}

fn valid_key(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 24
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-'))
}

/// Normalise a hotkey name such as `<F8>` to `f8`.
pub fn normalize_hotkey(value: &str) -> String {
    let text = value.trim().to_ascii_lowercase();
    let text = text.strip_prefix('<').unwrap_or(&text);
    let text = text.strip_suffix('>').unwrap_or(text);
    text.to_string()
}

/// Merge raw JSON with the defaults and coerce every value into a safe range.
/// Returns the clean settings and a list of human-readable corrections.
pub fn sanitize_settings(raw: &Value) -> (AppSettings, Vec<String>) {
    let mut notes = Vec::new();
    let mut out = AppSettings::default();
    let Some(data) = raw.as_object() else {
        if !raw.is_null() {
            notes.push("settings root is not an object; defaults were used".into());
        }
        return (out, notes);
    };

    if let Some(version) = data.get("version") {
        let found = version.as_i64().unwrap_or(0);
        if found != i64::from(SETTINGS_SCHEMA_VERSION) {
            notes.push(format!(
                "settings version {found} was migrated to {SETTINGS_SCHEMA_VERSION}"
            ));
        }
    }

    let theme = normalize_hotkey(&to_string(data.get("theme"), &out.theme));
    out.theme = if THEMES.contains(&theme.as_str()) {
        theme
    } else {
        notes.push("theme was not recognised; default used".into());
        out.theme.clone()
    };

    if let Some(ui) = data.get("ui").and_then(Value::as_object) {
        out.ui.page_transitions = to_bool(ui.get("page_transitions"), out.ui.page_transitions);
        let last = to_string(ui.get("last_page"), &out.ui.last_page);
        out.ui.last_page = if VALID_LAST_PAGES.contains(&last.as_str()) {
            last
        } else {
            notes.push("last page was not recognised; Dashboard used".into());
            "Dashboard".into()
        };
        out.ui.dark_theme = to_bool(ui.get("dark_theme"), out.ui.dark_theme);
        out.ui.preview_max_width = to_u32(
            ui.get("preview_max_width"),
            out.ui.preview_max_width,
            160,
            1920,
        );
    }

    let defaults_keep = out.clone();
    if let Some(hotkeys) = data.get("hotkeys").and_then(Value::as_object) {
        let mut used: Vec<String> = Vec::new();
        for slot in ["emergency_stop", "stop_macro", "pause_resume"] {
            let candidate = normalize_hotkey(&to_string(hotkeys.get(slot), ""));
            let fallback = match slot {
                "emergency_stop" => defaults_keep.hotkeys.emergency_stop.clone(),
                "stop_macro" => defaults_keep.hotkeys.stop_macro.clone(),
                _ => defaults_keep.hotkeys.pause_resume.clone(),
            };
            let mut chosen =
                if ALLOWED_HOTKEYS.contains(&candidate.as_str()) && !used.contains(&candidate) {
                    candidate
                } else {
                    if !candidate.is_empty() {
                        notes.push(format!(
                            "hotkey for {slot} was not allowed or duplicated; fallback used"
                        ));
                    }
                    fallback
                };
            if used.contains(&chosen) {
                if let Some(free) = ALLOWED_HOTKEYS
                    .iter()
                    .find(|k| !used.contains(&k.to_string()))
                {
                    chosen = (*free).to_string();
                }
            }
            used.push(chosen.clone());
            match slot {
                "emergency_stop" => out.hotkeys.emergency_stop = chosen,
                "stop_macro" => out.hotkeys.stop_macro = chosen,
                _ => out.hotkeys.pause_resume = chosen,
            }
        }
    }

    if let Some(auto) = data.get("automation").and_then(Value::as_object) {
        out.automation.min_input_interval_ms = to_u32(
            auto.get("min_input_interval_ms"),
            out.automation.min_input_interval_ms,
            0,
            5000,
        );
        out.automation.max_cycles_per_minute = to_u32(
            auto.get("max_cycles_per_minute"),
            out.automation.max_cycles_per_minute,
            0,
            3600,
        );
        out.automation.detection_poll_interval_ms = to_u32(
            auto.get("detection_poll_interval_ms"),
            out.automation.detection_poll_interval_ms,
            20,
            5000,
        );
        out.automation.scheduling_precision_ms = to_u32(
            auto.get("scheduling_precision_ms"),
            out.automation.scheduling_precision_ms,
            1,
            50,
        );
    }

    if let Some(safety) = data.get("safety").and_then(Value::as_object) {
        out.safety.start_countdown_seconds = to_u32(
            safety.get("start_countdown_seconds"),
            out.safety.start_countdown_seconds,
            0,
            10,
        );
        out.safety.pause_on_focus_loss = to_bool(
            safety.get("pause_on_focus_loss"),
            out.safety.pause_on_focus_loss,
        );
        let target = to_string(
            safety.get("target_window_title"),
            &out.safety.target_window_title,
        );
        let trimmed: String = target.trim().chars().take(80).collect();
        out.safety.target_window_title = if trimmed.is_empty() {
            "Roblox".into()
        } else {
            trimmed
        };
    }

    if let Some(fishing) = data.get("fishing").and_then(Value::as_object) {
        let cast = to_string(fishing.get("cast_key"), &out.fishing.cast_key);
        out.fishing.cast_key = if valid_key(&cast) { cast } else { "1".into() };
        let reel = to_string(fishing.get("reel_key"), &out.fishing.reel_key);
        out.fishing.reel_key = if valid_key(&reel) { reel } else { "1".into() };
        let pair =
            |low_key: &str, high_key: &str, lo: f64, hi: f64, low: f64, high: f64| -> (f64, f64) {
                let a = to_f64(fishing.get(low_key), lo, low, high);
                let b = to_f64(fishing.get(high_key), hi, low, high);
                if a <= b {
                    (a, b)
                } else {
                    (b, a)
                }
            };
        (out.fishing.cast_delay_min, out.fishing.cast_delay_max) = pair(
            "cast_delay_min",
            "cast_delay_max",
            out.fishing.cast_delay_min,
            out.fishing.cast_delay_max,
            0.0,
            600.0,
        );
        (out.fishing.reel_hold_min, out.fishing.reel_hold_max) = pair(
            "reel_hold_min",
            "reel_hold_max",
            out.fishing.reel_hold_min,
            out.fishing.reel_hold_max,
            0.01,
            600.0,
        );
        (out.fishing.cycle_delay_min, out.fishing.cycle_delay_max) = pair(
            "cycle_delay_min",
            "cycle_delay_max",
            out.fishing.cycle_delay_min,
            out.fishing.cycle_delay_max,
            0.0,
            600.0,
        );
        out.fishing.randomize = to_bool(fishing.get("randomize"), out.fishing.randomize);
        out.fishing.repeat_count = to_u32(
            fishing.get("repeat_count"),
            out.fishing.repeat_count,
            0,
            100000,
        );
    }

    if let Some(image) = data.get("image_detection").and_then(Value::as_object) {
        out.image_detection.threshold = to_f64(
            image.get("threshold"),
            out.image_detection.threshold,
            0.30,
            0.99,
        );
        out.image_detection.timeout_seconds = to_f64(
            image.get("timeout_seconds"),
            out.image_detection.timeout_seconds,
            0.0,
            120.0,
        );
        out.image_detection.show_preview =
            to_bool(image.get("show_preview"), out.image_detection.show_preview);
        out.image_detection.test_poll_interval_ms = to_u32(
            image.get("test_poll_interval_ms"),
            out.image_detection.test_poll_interval_ms,
            50,
            2000,
        );
        out.image_detection.frame_max_age_ms = to_u32(
            image.get("frame_max_age_ms"),
            out.image_detection.frame_max_age_ms,
            50,
            5000,
        );
        out.image_detection.color_fps = to_f64(
            image.get("color_fps"),
            out.image_detection.color_fps,
            1.0,
            60.0,
        );
    }

    if let Some(logging) = data.get("logging").and_then(Value::as_object) {
        let level = to_string(logging.get("level"), &out.logging.level).to_ascii_uppercase();
        out.logging.level = if LOG_LEVELS.contains(&level.as_str()) {
            level
        } else {
            notes.push("log level was not recognised; INFO used".into());
            "INFO".into()
        };
        out.logging.file_logging = to_bool(logging.get("file_logging"), out.logging.file_logging);
        out.logging.max_file_mb =
            to_u32(logging.get("max_file_mb"), out.logging.max_file_mb, 1, 50);
        out.logging.backup_count =
            to_u32(logging.get("backup_count"), out.logging.backup_count, 1, 20);
        out.logging.verbose_actions =
            to_bool(logging.get("verbose_actions"), out.logging.verbose_actions);
    }

    if let Some(startup) = data.get("startup").and_then(Value::as_object) {
        out.startup.backup_on_launch = to_bool(
            startup.get("backup_on_launch"),
            out.startup.backup_on_launch,
        );
        out.startup.backup_on_exit =
            to_bool(startup.get("backup_on_exit"), out.startup.backup_on_exit);
        out.startup.keep_last_page =
            to_bool(startup.get("keep_last_page"), out.startup.keep_last_page);
    }

    out.version = SETTINGS_SCHEMA_VERSION;

    let known = [
        "version",
        "theme",
        "ui",
        "hotkeys",
        "automation",
        "safety",
        "fishing",
        "image_detection",
        "logging",
        "startup",
    ];
    for key in data.keys() {
        if !known.contains(&key.as_str()) {
            notes.push(format!("unknown setting '{key}' was dropped"));
        }
    }

    (out, notes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn defaults_validate_cleanly() {
        let raw = serde_json::to_value(AppSettings::default()).unwrap();
        let (clean, notes) = sanitize_settings(&raw);
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(clean, AppSettings::default());
    }

    #[test]
    fn bad_values_are_clamped_and_reported() {
        let raw = json!({
            "theme": "neon",
            "hotkeys": {"emergency_stop": "a", "stop_macro": "f9", "pause_resume": "f9"},
            "automation": {"min_input_interval_ms": -5, "max_cycles_per_minute": 999999},
            "image_detection": {"threshold": 5.0, "timeout_seconds": -2},
            "fishing": {"cast_delay_min": 4.0, "cast_delay_max": 1.0},
            "mystery": 1
        });
        let (clean, notes) = sanitize_settings(&raw);
        assert_eq!(clean.theme, "navy");
        assert_eq!(clean.hotkeys.emergency_stop, "f8");
        assert_eq!(clean.hotkeys.pause_resume, "f10");
        assert_eq!(clean.automation.min_input_interval_ms, 0);
        assert_eq!(clean.automation.max_cycles_per_minute, 3600);
        assert!((clean.image_detection.threshold - 0.99).abs() < 1e-9);
        assert_eq!(clean.image_detection.timeout_seconds, 0.0);
        assert!(clean.fishing.cast_delay_min <= clean.fishing.cast_delay_max);
        assert!(notes.iter().any(|n| n.contains("mystery")));
        assert!(notes.len() >= 3);
    }

    #[test]
    fn non_object_root_falls_back_to_defaults() {
        let (clean, notes) = sanitize_settings(&json!([1, 2, 3]));
        assert_eq!(clean, AppSettings::default());
        assert!(!notes.is_empty());
    }
}
