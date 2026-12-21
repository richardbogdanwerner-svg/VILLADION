//! Macro run state machine. Every transition is checked.

use serde::{Deserialize, Serialize};

use crate::errors::{MacroError, MacroResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MacroState {
    Idle,
    Initializing,
    Running,
    Paused,
    Stopping,
    Stopped,
    Error,
}

impl MacroState {
    pub fn as_str(&self) -> &'static str {
        match self {
            MacroState::Idle => "IDLE",
            MacroState::Initializing => "INITIALIZING",
            MacroState::Running => "RUNNING",
            MacroState::Paused => "PAUSED",
            MacroState::Stopping => "STOPPING",
            MacroState::Stopped => "STOPPED",
            MacroState::Error => "ERROR",
        }
    }

    /// True while a run owns the worker thread.
    pub fn is_active(&self) -> bool {
        matches!(
            self,
            MacroState::Initializing
                | MacroState::Running
                | MacroState::Paused
                | MacroState::Stopping
        )
    }

    /// True when `start` is accepted.
    pub fn can_start(&self) -> bool {
        matches!(
            self,
            MacroState::Idle | MacroState::Stopped | MacroState::Error
        )
    }

    /// Allowed transitions of the state machine.
    pub fn allowed_transitions(&self) -> &'static [MacroState] {
        use MacroState::*;
        match self {
            Idle => &[Initializing],
            Initializing => &[Running, Stopping, Stopped, Error],
            Running => &[Paused, Stopping, Stopped, Error],
            Paused => &[Running, Stopping, Stopped, Error],
            Stopping => &[Stopped, Error],
            Stopped => &[Initializing],
            Error => &[Initializing, Stopped],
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
            Initializing,
            Running,
            Paused,
            Running,
            Stopping,
            Stopped,
            Initializing,
            Running,
            Stopped,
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
        assert!(Stopped.transition(Running).is_err());
        assert!(Paused.transition(Stopped).is_ok());
        assert!(Paused.transition(Stopping).is_ok());
        assert!(Error.transition(Running).is_err());
        assert!(Running.transition(Initializing).is_err());
        assert!(Stopping.transition(Running).is_err());
        assert!(Initializing.transition(Error).is_ok());
    }

    #[test]
    fn every_state_has_a_label() {
        for state in [
            Idle,
            Initializing,
            Running,
            Paused,
            Stopping,
            Stopped,
            Error,
        ] {
            assert!(!state.as_str().is_empty());
        }
        assert_eq!(Running.as_str(), "RUNNING");
    }
}
