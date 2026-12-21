//! Configuration system: versioned settings, validation, recovery, backups,
//! profile import/export and the application data layout.

pub mod backups;
pub mod manager;
pub mod settings;

pub use manager::{ConfigManager, SettingsLoadReport};
pub use settings::{
    sanitize_settings, AppSettings, AutomationSettings, FishingSettings, HotkeySettings,
    ImageDetectionSettings, LoggingSettings, SafetySettings, StartupSettings, UiSettings,
    SETTINGS_SCHEMA_VERSION,
};
