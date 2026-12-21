//! Unified detection result model shared by every recognition strategy.

use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use villadion_core::{Point, Rect};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum StrategyKind {
    TemplateMatching,
    ColorTracking,
    PixelDetection,
    Fusion,
}

impl StrategyKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            StrategyKind::TemplateMatching => "template_matching",
            StrategyKind::ColorTracking => "color_tracking",
            StrategyKind::PixelDetection => "pixel_detection",
            StrategyKind::Fusion => "fusion",
        }
    }
}

/// Standard result for every detection strategy.
///
/// `quality` is only filled when the algorithm computes a real score:
/// normalized cross-correlation for template matching, pixel coverage for
/// color tracking, colour similarity for pixel detection. There is no invented
/// probability here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DetectionResult {
    pub detected: bool,
    /// Wall-clock time in Unix milliseconds.
    pub timestamp_unix_ms: u64,
    /// Monotonic frame timestamp in milliseconds since capture source start.
    pub frame_timestamp_ms: f64,
    pub frame_id: Option<u64>,
    pub bounding_box: Option<Rect>,
    pub center: Option<Point>,
    pub area: Option<u32>,
    pub quality: Option<f32>,
    pub processing_time_ms: f64,
    pub tracking_id: Option<u64>,
    pub error: Option<String>,
    pub strategy: StrategyKind,
    /// Strategy-specific diagnostic text (for example "4 objects").
    pub detail: String,
}

impl DetectionResult {
    pub fn empty(strategy: StrategyKind) -> Self {
        Self {
            detected: false,
            timestamp_unix_ms: now_unix_ms(),
            frame_timestamp_ms: 0.0,
            frame_id: None,
            bounding_box: None,
            center: None,
            area: None,
            quality: None,
            processing_time_ms: 0.0,
            tracking_id: None,
            error: None,
            strategy,
            detail: String::new(),
        }
    }

    pub fn failed(strategy: StrategyKind, message: impl Into<String>) -> Self {
        let mut result = Self::empty(strategy);
        result.error = Some(message.into());
        result.detail = "error".into();
        result
    }

    pub fn with_box(mut self, rect: Rect) -> Self {
        self.bounding_box = Some(rect);
        self.center = Some(rect.center());
        self.area = Some(rect.area().min(u64::from(u32::MAX)) as u32);
        self
    }
}

pub fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// A recognition provider used by the macro engine and the UI.
pub trait DetectionProvider: Send + Sync {
    /// Find a template image on the current screen.
    fn template_match(&self, template: &str, threshold: f32) -> DetectionResult;
    /// Run one color tracking profile by id or name.
    fn color_detect(&self, profile: &str) -> DetectionResult;
    /// Check whether a specific tracking id is visible for a profile.
    fn tracking_id_present(&self, profile: &str, tracking_id: u64) -> DetectionResult;
    /// Combine template matching and color tracking with temporal validation.
    fn fused_detect(&self, template: &str, threshold: f32, profile: &str) -> DetectionResult;
    /// Forget temporary tracking state (called when a macro run starts or ends).
    fn reset(&self) {}
}

/// A provider that always fails. Useful for tests of error paths.
pub struct UnavailableProvider(pub String);

impl DetectionProvider for UnavailableProvider {
    fn template_match(&self, _template: &str, _threshold: f32) -> DetectionResult {
        DetectionResult::failed(StrategyKind::TemplateMatching, self.0.clone())
    }
    fn color_detect(&self, _profile: &str) -> DetectionResult {
        DetectionResult::failed(StrategyKind::ColorTracking, self.0.clone())
    }
    fn tracking_id_present(&self, _profile: &str, _tracking_id: u64) -> DetectionResult {
        DetectionResult::failed(StrategyKind::ColorTracking, self.0.clone())
    }
    fn fused_detect(&self, _template: &str, _threshold: f32, _profile: &str) -> DetectionResult {
        DetectionResult::failed(StrategyKind::Fusion, self.0.clone())
    }
}
