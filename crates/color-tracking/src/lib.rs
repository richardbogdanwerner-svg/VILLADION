//! Color Tracking Engine.
//!
//! The engine is a recognition provider. It converts frames to HSV, applies
//! the intervals of a color profile, reduces noise, finds connected objects
//! and gives them stable tracking ids across frames.
//!
//! Lighting limits: a color profile is written for one lighting condition.
//! Brightness changes, bloom, fog, water reflections and transparent overlays
//! move the HSV values. Widen the V and S ranges or pick a new colour sample
//! when that happens. Some games change object colour with effects; the engine
//! cannot remove that change.

pub mod hsv;
pub mod profile;
pub mod segmentation;
pub mod store;
pub mod tracker;

pub use hsv::{hsv_to_rgb, rgb_to_hsv, Hsv, Rgb};
pub use profile::{
    default_intervals_for, new_profile_id, ColorProfile, HueInterval, ProfileError, PROFILE_SCHEMA,
    PROFILE_VERSION,
};
pub use segmentation::{
    apply_morphology, components, detect_blobs, detect_timed, mask_image, Blob,
};
pub use store::ProfileStore;
pub use tracker::{TrackState, TrackedObject, Tracker, TrackerStats};

use std::time::Instant;

use villadion_core::Frame;

/// One frame of color tracking output.
#[derive(Debug, Clone)]
pub struct ColorFrameResult {
    pub objects: Vec<TrackedObject>,
    pub total_blobs: usize,
    pub processing_ms: f64,
    pub tracker: TrackerStats,
}

/// Stateful color tracker: profile plus temporal identity.
pub struct ColorTracker {
    profile: ColorProfile,
    tracker: Tracker,
}

impl ColorTracker {
    pub fn new(profile: ColorProfile) -> Self {
        Self {
            tracker: Tracker::new(80.0),
            profile,
        }
    }

    pub fn profile(&self) -> &ColorProfile {
        &self.profile
    }

    pub fn set_profile(&mut self, profile: ColorProfile) {
        self.profile = profile;
    }

    pub fn reset(&mut self) {
        self.tracker.reset();
    }

    /// Detect and track objects in one frame.
    pub fn process(&mut self, frame: &Frame, now: Instant) -> ColorFrameResult {
        let (blobs, processing_ms) = detect_timed(frame, &self.profile);
        let total_blobs = blobs.len();
        let max_age = std::time::Duration::from_secs_f64(self.profile.max_age_seconds.max(0.05));
        let reacquire =
            std::time::Duration::from_secs_f64(self.profile.reacquisition_seconds.max(0.1));
        let objects = self.tracker.update(blobs, now, max_age, reacquire);
        ColorFrameResult {
            objects,
            total_blobs,
            processing_ms,
            tracker: self.tracker.stats(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;
    use std::time::Duration;

    #[test]
    fn tracker_keeps_identity_over_moving_frames() {
        let mut profile = ColorProfile::new("red", Rgb::new(255, 0, 0)).unwrap();
        profile.morphology = 0;
        let mut tracker = ColorTracker::new(profile);
        let t0 = Instant::now();
        let mut last_id = 0;
        for step in 0..5u32 {
            let mut frame = Frame::black(120, 80, &AtomicU64::new(1));
            frame.fill_rect(10 + step * 4, 20, 14, 14, [255, 0, 0]);
            let result = tracker.process(&frame, t0 + Duration::from_millis(u64::from(step) * 100));
            assert_eq!(result.objects.len(), 1);
            if step == 0 {
                last_id = result.objects[0].tracking_id;
            }
            assert_eq!(result.objects[0].tracking_id, last_id);
        }
    }
}
