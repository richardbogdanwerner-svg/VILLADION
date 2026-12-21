//! Global hotkey system: configurable bindings, conflict detection, a
//! platform listener abstraction and safe cleanup.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use thiserror::Error;
use tracing::{info, warn};

/// Callback invoked when a registered hotkey is pressed.
pub type HotkeyCallback = Arc<dyn Fn(HotkeyAction) + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HotkeyAction {
    EmergencyStop,
    StopMacro,
    PauseResume,
}

impl HotkeyAction {
    pub fn label(&self) -> &'static str {
        match self {
            HotkeyAction::EmergencyStop => "emergency_stop",
            HotkeyAction::StopMacro => "stop_macro",
            HotkeyAction::PauseResume => "pause_resume",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyBinding {
    pub action: HotkeyAction,
    pub hotkey: String,
    pub label: String,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum HotkeyError {
    #[error("hotkey '{0}' is not valid; use a function key (f1-f12), pause or scroll_lock")]
    InvalidKey(String),
    #[error("hotkey '{0}' is used by more than one action")]
    Conflict(String),
    #[error("hotkey listener error: {0}")]
    Listener(String),
    #[error("global hotkeys are not supported on this platform")]
    Unsupported,
}

/// Normalise a hotkey name: trim, lower-case, strip angle brackets.
pub fn normalize_hotkey(value: &str) -> String {
    let text = value.trim().to_ascii_lowercase();
    let text = text.strip_prefix('<').unwrap_or(&text);
    text.strip_suffix('>').unwrap_or(text).to_string()
}

pub fn is_valid_hotkey(value: &str) -> bool {
    let key = normalize_hotkey(value);
    let function_key = key
        .strip_prefix('f')
        .and_then(|n| n.parse::<u8>().ok())
        .map(|n| (1..=12).contains(&n))
        .unwrap_or(false);
    function_key || matches!(key.as_str(), "pause" | "scroll_lock")
}

#[derive(Debug, Clone, Default)]
pub struct HotkeyRegistry {
    bindings: Vec<HotkeyBinding>,
}

impl HotkeyRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Build a registry from the three configured hotkeys.
    /// Conflicts are reported as an error; nothing is registered silently.
    pub fn from_settings(
        emergency_stop: &str,
        stop_macro: &str,
        pause_resume: &str,
    ) -> Result<Self, HotkeyError> {
        let mut registry = Self::new();
        registry.set(HotkeyAction::EmergencyStop, emergency_stop)?;
        registry.set(HotkeyAction::StopMacro, stop_macro)?;
        registry.set(HotkeyAction::PauseResume, pause_resume)?;
        Ok(registry)
    }

    fn set(&mut self, action: HotkeyAction, hotkey: &str) -> Result<(), HotkeyError> {
        let key = normalize_hotkey(hotkey);
        if !is_valid_hotkey(&key) {
            return Err(HotkeyError::InvalidKey(hotkey.to_string()));
        }
        if let Some(other) = self
            .bindings
            .iter()
            .find(|b| b.hotkey == key && b.action != action)
        {
            return Err(HotkeyError::Conflict(format!(
                "{key} ({}, {})",
                other.action.label(),
                action.label()
            )));
        }
        let label = match action {
            HotkeyAction::EmergencyStop => "Emergency stop",
            HotkeyAction::StopMacro => "Stop macro",
            HotkeyAction::PauseResume => "Pause / Resume",
        };
        self.bindings.retain(|b| b.action != action);
        self.bindings.push(HotkeyBinding {
            action,
            hotkey: key,
            label: label.to_string(),
        });
        Ok(())
    }

    pub fn bindings(&self) -> &[HotkeyBinding] {
        &self.bindings
    }

    /// Find conflicts between the given bindings.
    pub fn find_conflicts(bindings: &[HotkeyBinding]) -> Vec<String> {
        let mut seen: HashMap<String, HotkeyAction> = HashMap::new();
        let mut conflicts = Vec::new();
        for binding in bindings {
            let key = normalize_hotkey(&binding.hotkey);
            if let Some(first) = seen.get(&key) {
                conflicts.push(format!(
                    "{key} is bound to both {} and {}",
                    first.label(),
                    binding.action.label()
                ));
            } else {
                seen.insert(key, binding.action);
            }
        }
        conflicts
    }

    pub fn action_for(&self, key: &str) -> Option<HotkeyAction> {
        let key = normalize_hotkey(key);
        self.bindings
            .iter()
            .find(|b| b.hotkey == key)
            .map(|b| b.action)
    }
}

/// A platform hotkey listener. Implementations call the callback on press.
pub trait HotkeyListener: Send + Sync {
    /// Register the bindings and start listening.
    fn start(&self, registry: HotkeyRegistry, callback: HotkeyCallback) -> Result<(), HotkeyError>;
    /// Stop listening and unregister everything.
    fn stop(&self);
    /// Platform backend name for diagnostics.
    fn backend_name(&self) -> &str;
}

/// In-process listener used by tests and by environments without a global
/// hook. Keys are delivered through `inject_key` (for example from the UI).
#[derive(Default)]
pub struct LocalListener {
    registry: Mutex<HotkeyRegistry>,
    callback: Mutex<Option<HotkeyCallback>>,
    running: AtomicBool,
}

impl LocalListener {
    pub fn new() -> Self {
        Self::default()
    }

    /// Simulate a key press. Only registered keys trigger an action.
    pub fn inject_key(&self, key: &str) -> Option<HotkeyAction> {
        if !self.running.load(Ordering::Relaxed) {
            return None;
        }
        let action = self
            .registry
            .lock()
            .expect("hotkey registry lock")
            .action_for(key)?;
        let callback = self.callback.lock().expect("hotkey callback lock").clone();
        if let Some(callback) = callback {
            callback(action);
        }
        Some(action)
    }
}

impl HotkeyListener for LocalListener {
    fn start(&self, registry: HotkeyRegistry, callback: HotkeyCallback) -> Result<(), HotkeyError> {
        let conflicts = HotkeyRegistry::find_conflicts(registry.bindings());
        if let Some(first) = conflicts.first() {
            return Err(HotkeyError::Conflict(first.clone()));
        }
        *self.registry.lock().expect("hotkey registry lock") = registry;
        *self.callback.lock().expect("hotkey callback lock") = Some(callback);
        self.running.store(true, Ordering::Relaxed);
        Ok(())
    }

    fn stop(&self) {
        self.running.store(false, Ordering::Relaxed);
        *self.callback.lock().expect("hotkey callback lock") = None;
        *self.registry.lock().expect("hotkey registry lock") = HotkeyRegistry::new();
    }

    fn backend_name(&self) -> &str {
        "local"
    }
}

/// Owns the active listener and guarantees cleanup on stop and drop.
pub struct HotkeyManager {
    listener: Arc<dyn HotkeyListener>,
    registry: Mutex<HotkeyRegistry>,
    status: Mutex<String>,
}

impl HotkeyManager {
    pub fn new(listener: Arc<dyn HotkeyListener>) -> Self {
        Self {
            listener,
            registry: Mutex::new(HotkeyRegistry::new()),
            status: Mutex::new("not registered".into()),
        }
    }

    /// Validate, register and start the configured bindings.
    pub fn register(
        &self,
        emergency_stop: &str,
        stop_macro: &str,
        pause_resume: &str,
        callback: HotkeyCallback,
    ) -> Result<(), HotkeyError> {
        let registry = HotkeyRegistry::from_settings(emergency_stop, stop_macro, pause_resume)?;
        self.listener.start(registry.clone(), callback)?;
        *self.registry.lock().expect("hotkey registry lock") = registry;
        let mut status = self.status.lock().expect("hotkey status lock");
        *status = format!("registered ({})", self.listener.backend_name());
        info!(backend = self.listener.backend_name(), "hotkeys registered");
        Ok(())
    }

    /// Remove every registration.
    pub fn unregister(&self) {
        self.listener.stop();
        *self.registry.lock().expect("hotkey registry lock") = HotkeyRegistry::new();
        *self.status.lock().expect("hotkey status lock") = "not registered".into();
        info!("hotkeys unregistered");
    }

    pub fn registry(&self) -> HotkeyRegistry {
        self.registry.lock().expect("hotkey registry lock").clone()
    }

    pub fn status(&self) -> String {
        self.status.lock().expect("hotkey status lock").clone()
    }

    pub fn backend_name(&self) -> String {
        self.listener.backend_name().to_string()
    }
}

impl Drop for HotkeyManager {
    fn drop(&mut self) {
        if let Err(err) =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.listener.stop()))
        {
            warn!(?err, "hotkey cleanup failed");
        }
    }
}

/// A listener placeholder for platforms without a global hook.
pub struct UnsupportedListener;

impl HotkeyListener for UnsupportedListener {
    fn start(
        &self,
        _registry: HotkeyRegistry,
        _callback: HotkeyCallback,
    ) -> Result<(), HotkeyError> {
        Err(HotkeyError::Unsupported)
    }
    fn stop(&self) {}
    fn backend_name(&self) -> &str {
        "unsupported"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn registry_parses_and_detects_conflicts() {
        let registry = HotkeyRegistry::from_settings("f8", "f9", "f10").unwrap();
        assert_eq!(
            registry.action_for("<F8>"),
            Some(HotkeyAction::EmergencyStop)
        );
        assert_eq!(registry.action_for("f10"), Some(HotkeyAction::PauseResume));
        assert_eq!(registry.action_for("f1"), None);

        let conflict = HotkeyRegistry::from_settings("f8", "f8", "f10").unwrap_err();
        assert!(matches!(conflict, HotkeyError::Conflict(_)));
        let invalid = HotkeyRegistry::from_settings("a", "f9", "f10").unwrap_err();
        assert!(matches!(invalid, HotkeyError::InvalidKey(_)));
        assert!(is_valid_hotkey("F12"));
        assert!(!is_valid_hotkey("f13"));
        assert!(!is_valid_hotkey("ctrl+a"));
    }

    #[test]
    fn local_listener_triggers_registered_actions_only() {
        let listener = Arc::new(LocalListener::new());
        let manager = HotkeyManager::new(listener.clone());
        let hits = Arc::new(AtomicUsize::new(0));
        let counter = hits.clone();
        manager
            .register(
                "f8",
                "f9",
                "f10",
                Arc::new(move |action| {
                    if action == HotkeyAction::EmergencyStop {
                        counter.fetch_add(1, Ordering::Relaxed);
                    }
                }),
            )
            .unwrap();
        assert_eq!(listener.inject_key("f8"), Some(HotkeyAction::EmergencyStop));
        assert_eq!(listener.inject_key("f9"), Some(HotkeyAction::StopMacro));
        assert_eq!(listener.inject_key("f1"), None);
        assert_eq!(hits.load(Ordering::Relaxed), 1);

        manager.unregister();
        assert_eq!(listener.inject_key("f8"), None);
        assert!(listener.inject_key("f8").is_none());
    }

    #[test]
    fn unsupported_listener_reports_error() {
        let manager = HotkeyManager::new(Arc::new(UnsupportedListener));
        let result = manager.register("f8", "f9", "f10", Arc::new(|_| {}));
        assert_eq!(result, Err(HotkeyError::Unsupported));
    }
}
