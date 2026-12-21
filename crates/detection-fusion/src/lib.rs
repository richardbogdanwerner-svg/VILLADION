//! Detection Fusion: coordinates template matching and color tracking,
//! validates consistency, rejects stale frames and smooths detection state
//! over time so unstable results do not cause unstable macro actions.

pub mod fusion;

pub use fusion::{
    log_profile_missing, FusionConfig, FusionDiagnostic, FusionEngine, FusionSnapshot,
    TemporalState, FUSION_SCHEMA,
};
