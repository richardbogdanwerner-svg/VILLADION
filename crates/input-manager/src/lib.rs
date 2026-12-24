//! Input abstraction: backends, input state tracking and focus validation.
//!
//! The input state manager remembers which keys and mouse buttons are held
//! down. It releases them on stop, on errors and on shutdown, so no key stays
//! stuck in the game or in another application. Duplicate press or release
//! requests are filtered out.

use std::collections::BTreeSet;
use std::sync::Mutex;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum InputError {
    #[error("input backend unavailable: {0}")]
    Unavailable(String),
    #[error("input rejected: {0}")]
    Rejected(String),
    #[error("input backend error: {0}")]
    Backend(String),
}

pub type InputResult<T> = std::result::Result<T, InputError>;

/// One recorded event. `at` is a monotonic timestamp.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InputEvent {
    pub kind: InputKind,
    pub key: String,
    pub at_ms: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum InputKind {
    KeyDown,
    KeyUp,
    KeyTap,
    MouseDown,
    MouseUp,
    MouseClick,
    MouseMove,
}

/// A backend that sends real input events.
pub trait InputBackend: Send + Sync {
    fn key_down(&self, key: &str) -> InputResult<()>;
    fn key_up(&self, key: &str) -> InputResult<()>;
    fn key_tap(&self, key: &str) -> InputResult<()>;
    fn mouse_down(&self, button: &str) -> InputResult<()>;
    fn mouse_up(&self, button: &str) -> InputResult<()>;
    fn mouse_click(&self, button: &str, clicks: u32) -> InputResult<()>;
    /// Move the cursor to absolute screen coordinates.
    fn mouse_move(&self, x: i32, y: i32) -> InputResult<()>;
    fn name(&self) -> &str;
}

/// Records events in memory. Used by tests and by the offline simulator.
#[derive(Default)]
pub struct RecordingBackend {
    events: Mutex<Vec<InputEvent>>,
    start: Mutex<Option<Instant>>,
}

impl RecordingBackend {
    pub fn new() -> Self {
        Self::default()
    }

    fn push(&self, kind: InputKind, key: &str) {
        let mut start = self.start.lock().expect("recording lock");
        let origin = *start.get_or_insert_with(Instant::now);
        drop(start);
        let at_ms = origin.elapsed().as_secs_f64() * 1000.0;
        self.events
            .lock()
            .expect("recording lock")
            .push(InputEvent {
                kind,
                key: key.to_string(),
                at_ms,
            });
    }

    pub fn events(&self) -> Vec<InputEvent> {
        self.events.lock().expect("recording lock").clone()
    }

    pub fn clear(&self) {
        self.events.lock().expect("recording lock").clear();
    }

    pub fn count(&self) -> usize {
        self.events.lock().expect("recording lock").len()
    }
}

impl InputBackend for RecordingBackend {
    fn key_down(&self, key: &str) -> InputResult<()> {
        self.push(InputKind::KeyDown, key);
        Ok(())
    }
    fn key_up(&self, key: &str) -> InputResult<()> {
        self.push(InputKind::KeyUp, key);
        Ok(())
    }
    fn key_tap(&self, key: &str) -> InputResult<()> {
        self.push(InputKind::KeyTap, key);
        Ok(())
    }
    fn mouse_down(&self, button: &str) -> InputResult<()> {
        self.push(InputKind::MouseDown, button);
        Ok(())
    }
    fn mouse_up(&self, button: &str) -> InputResult<()> {
        self.push(InputKind::MouseUp, button);
        Ok(())
    }
    fn mouse_click(&self, button: &str, clicks: u32) -> InputResult<()> {
        for _ in 0..clicks.max(1) {
            self.push(InputKind::MouseClick, button);
        }
        Ok(())
    }
    fn mouse_move(&self, x: i32, y: i32) -> InputResult<()> {
        self.push(InputKind::MouseMove, &format!("{x},{y}"));
        Ok(())
    }
    fn name(&self) -> &str {
        "recording"
    }
}

/// A backend that always fails. Used to test error handling.
pub struct FailingBackend;

impl InputBackend for FailingBackend {
    fn key_down(&self, _key: &str) -> InputResult<()> {
        Err(InputError::Backend("simulated input failure".into()))
    }
    fn key_up(&self, _key: &str) -> InputResult<()> {
        Err(InputError::Backend("simulated input failure".into()))
    }
    fn key_tap(&self, _key: &str) -> InputResult<()> {
        Err(InputError::Backend("simulated input failure".into()))
    }
    fn mouse_down(&self, _button: &str) -> InputResult<()> {
        Err(InputError::Backend("simulated input failure".into()))
    }
    fn mouse_up(&self, _button: &str) -> InputResult<()> {
        Err(InputError::Backend("simulated input failure".into()))
    }
    fn mouse_click(&self, _button: &str, _clicks: u32) -> InputResult<()> {
        Err(InputError::Backend("simulated input failure".into()))
    }
    fn mouse_move(&self, _x: i32, _y: i32) -> InputResult<()> {
        Err(InputError::Backend("simulated input failure".into()))
    }
    fn name(&self) -> &str {
        "failing"
    }
}

/// Validates that the target window has focus before input is sent.
pub trait FocusValidator: Send + Sync {
    /// Return true when input may go to the target.
    fn is_target_focused(&self) -> bool;
    /// Human-readable description of the target.
    fn target_name(&self) -> String;
}

/// Focus validator that always allows input (used when no target is set).
pub struct AlwaysFocused;

impl FocusValidator for AlwaysFocused {
    fn is_target_focused(&self) -> bool {
        true
    }
    fn target_name(&self) -> String {
        "any window".into()
    }
}

/// Tracks held keys and buttons and guarantees they are released.
pub struct InputStateManager {
    held_keys: Mutex<BTreeSet<String>>,
    held_buttons: Mutex<BTreeSet<String>>,
    released_on_cleanup: Mutex<u64>,
}

impl Default for InputStateManager {
    fn default() -> Self {
        Self::new()
    }
}

impl InputStateManager {
    pub fn new() -> Self {
        Self {
            held_keys: Mutex::new(BTreeSet::new()),
            held_buttons: Mutex::new(BTreeSet::new()),
            released_on_cleanup: Mutex::new(0),
        }
    }

    pub fn held_keys(&self) -> Vec<String> {
        self.held_keys
            .lock()
            .expect("input state lock")
            .iter()
            .cloned()
            .collect()
    }

    pub fn held_buttons(&self) -> Vec<String> {
        self.held_buttons
            .lock()
            .expect("input state lock")
            .iter()
            .cloned()
            .collect()
    }

    pub fn is_key_held(&self, key: &str) -> bool {
        self.held_keys
            .lock()
            .expect("input state lock")
            .contains(key)
    }

    pub fn is_button_held(&self, button: &str) -> bool {
        self.held_buttons
            .lock()
            .expect("input state lock")
            .contains(button)
    }

    /// Press and hold a key. A second press of the same held key is ignored.
    pub fn press_key(&self, backend: &dyn InputBackend, key: &str) -> InputResult<bool> {
        {
            let mut held = self.held_keys.lock().expect("input state lock");
            if held.contains(key) {
                return Ok(false);
            }
            held.insert(key.to_string());
        }
        if let Err(err) = backend.key_down(key) {
            self.held_keys.lock().expect("input state lock").remove(key);
            return Err(err);
        }
        Ok(true)
    }

    /// Release a held key. Releasing a key that is not held is ignored.
    pub fn release_key(&self, backend: &dyn InputBackend, key: &str) -> InputResult<bool> {
        {
            let mut held = self.held_keys.lock().expect("input state lock");
            if !held.remove(key) {
                return Ok(false);
            }
        }
        backend.key_up(key)?;
        Ok(true)
    }

    /// Tap a key once: press, then release.
    pub fn tap_key(&self, backend: &dyn InputBackend, key: &str) -> InputResult<()> {
        if self.is_key_held(key) {
            // Do not send a second key-down for a key that is already held.
            self.release_key(backend, key)?;
        }
        backend.key_tap(key)
    }

    pub fn click(&self, backend: &dyn InputBackend, button: &str, clicks: u32) -> InputResult<()> {
        backend.mouse_click(button, clicks.max(1))
    }

    /// Release every held key and button. Safe to call more than once.
    pub fn release_all(&self, backend: &dyn InputBackend) -> usize {
        let keys: Vec<String> = {
            let held = self.held_keys.lock().expect("input state lock");
            held.iter().cloned().collect()
        };
        let buttons: Vec<String> = {
            let held = self.held_buttons.lock().expect("input state lock");
            held.iter().cloned().collect()
        };
        let mut released = 0;
        for key in keys {
            if self.release_key(backend, &key).unwrap_or(false) {
                released += 1;
            }
        }
        for button in buttons {
            let removed = self
                .held_buttons
                .lock()
                .expect("input state lock")
                .remove(&button);
            if removed && backend.mouse_up(&button).is_ok() {
                released += 1;
            }
        }
        if released > 0 {
            *self.released_on_cleanup.lock().expect("input state lock") += released as u64;
        }
        released
    }

    pub fn released_on_cleanup(&self) -> u64 {
        *self.released_on_cleanup.lock().expect("input state lock")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn press_and_release_deduplicates() {
        let backend = RecordingBackend::new();
        let state = InputStateManager::new();
        assert!(state.press_key(&backend, "1").unwrap());
        assert!(!state.press_key(&backend, "1").unwrap());
        assert_eq!(backend.count(), 1);
        assert!(state.release_key(&backend, "1").unwrap());
        assert!(!state.release_key(&backend, "1").unwrap());
        assert_eq!(backend.count(), 2);
        assert!(state.held_keys().is_empty());
    }

    #[test]
    fn release_all_clears_held_state() {
        let backend = RecordingBackend::new();
        let state = InputStateManager::new();
        state.press_key(&backend, "w").unwrap();
        state.press_key(&backend, "space").unwrap();
        let released = state.release_all(&backend);
        assert_eq!(released, 2);
        assert!(state.held_keys().is_empty());
        assert_eq!(state.released_on_cleanup(), 2);
        assert_eq!(state.release_all(&backend), 0);
    }

    #[test]
    fn failing_backend_does_not_leave_state_held() {
        let state = InputStateManager::new();
        assert!(state.press_key(&FailingBackend, "1").is_err());
        assert!(!state.is_key_held("1"));
    }

    #[test]
    fn tap_releases_stale_hold_first() {
        let backend = RecordingBackend::new();
        let state = InputStateManager::new();
        state.press_key(&backend, "1").unwrap();
        state.tap_key(&backend, "1").unwrap();
        assert!(!state.is_key_held("1"));
        let kinds: Vec<InputKind> = backend.events().into_iter().map(|e| e.kind).collect();
        assert_eq!(
            kinds,
            vec![InputKind::KeyDown, InputKind::KeyUp, InputKind::KeyTap]
        );
    }
}
