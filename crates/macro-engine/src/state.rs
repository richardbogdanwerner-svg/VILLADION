//! Macro run state machine. Every transition is checked.

use serde::{Deserialize, Serialize};

use crate::errors::{MacroError, MacroResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MacroState {
    Idle,
    Starting,
    Running,
    Pausing,
    Paused,
    Stopping,
    Completed,
    Failed,
    EmergencyStopped,
}

impl MacroState {
    pub fn as_str(&self) -> &'static str {
        match self {
            MacroState::Idle => "IDLE",
            MacroState::Starting => "STARTING",
            MacroState::Running => "RUNNING",
            MacroState::Pausing => "PAUSING",
            MacroState::Paused => "PAUSED",
            MacroState::Stopping => "STOPPING",
            MacroState::Completed => "COMPLETED",
            MacroState::Failed => "FAILED",
            MacroState::EmergencyStopped => "EMERGENCY_STOPPED",
        }
    }

    /// True while a run owns the worker thread.
    pub fn is_active(&self) -> bool {
        matches!(
            self,
            MacroState::Starting
                | MacroState::Running
                | MacroState::Pausing
                | MacroState::Paused
                | MacroState::Stopping
        )
    }

    /// True when `start` is accepted.
    pub fn can_start(&self) -> bool {
        matches!(
            self,
            MacroState::Idle
                | MacroState::Completed
                | MacroState::Failed
                | MacroState::EmergencyStopped
        )
    }

    /// Allowed transitions of the state machine.
    pub fn allowed_transitions(&self) -> &'static [MacroState] {
        use MacroState::*;
        match self {
            Idle => &[Starting],
            Starting => &[Running, Stopping, Completed, Failed, EmergencyStopped],
            Running => &[Pausing, Stopping, Completed, Failed, EmergencyStopped],
            Pausing => &[
                Paused,
                Running,
                Stopping,
                Completed,
                Failed,
                EmergencyStopped,
            ],
            Paused => &[Running, Stopping, Completed, Failed, EmergencyStopped],
            Stopping => &[Completed, Failed, EmergencyStopped],
            Completed => &[Starting],
            Failed => &[Starting],
            EmergencyStopped => &[Starting],
        }
    }

    pub fn can_transition_to(&self, next: MacroState) -> bool {
        self.allowed_transitions().contains(&next)
    }

    /// Check a transition, or return `InvalidTransition`.
    pub fn transition(&self, next: MacroState) -> MacroResult<()> {
        if self.can_transition_to(next) {
            Ok(())
        } else {
            Err(MacroError::InvalidTransition {
                from: *self,
                to: next,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::MacroState::*;

    #[test]
    fn valid_lifecycle_passes() {
        let path = [
            Idle,
            Starting,
            Running,
            Pausing,
            Paused,
            Running,
            Stopping,
            Completed,
            Starting,
            Running,
            Stopping,
            EmergencyStopped,
            Starting,
            Running,
            Stopping,
            Failed,
        ];
        for pair in path.windows(2) {
            let from = pair[0];
            let to = pair[1];
            assert!(
                from.transition(to).is_ok(),
                "{from:?} -> {to:?} should be valid"
            );
        }
    }

    #[test]
    fn invalid_transitions_are_rejected() {
        assert!(Idle.transition(Running).is_err());
        assert!(Idle.transition(Paused).is_err());
        assert!(Completed.transition(Running).is_err());
        assert!(Paused.transition(Completed).is_ok());
        assert!(Paused.transition(Stopping).is_ok());
        assert!(Failed.transition(Running).is_err());
        assert!(Running.transition(Starting).is_err());
        assert!(Stopping.transition(Running).is_err());
        assert!(Starting.transition(Failed).is_ok());
        assert!(Pausing.transition(Paused).is_ok());
        assert!(Running.transition(Paused).is_err());
        assert!(EmergencyStopped.transition(Starting).is_ok());
    }

    #[test]
    fn every_state_has_a_label() {
        for state in [
            Idle,
            Starting,
            Running,
            Pausing,
            Paused,
            Stopping,
            Completed,
            Failed,
            EmergencyStopped,
        ] {
            assert!(!state.as_str().is_empty());
        }
        assert_eq!(Running.as_str(), "RUNNING");
        assert_eq!(EmergencyStopped.as_str(), "EMERGENCY_STOPPED");
    }
}
