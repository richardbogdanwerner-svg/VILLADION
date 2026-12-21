//! Vision Engine: detection result model, template matching, pixel detection
//! and the bounded frame capture pipeline.
//!
//! Color tracking lives in the `color_tracking` crate. Detection fusion lives
//! in the `detection_fusion` crate and implements `DetectionProvider` from
//! this crate.

pub mod pipeline;
pub mod pixel;
pub mod template;
pub mod types;

pub use pipeline::{BufferStats, CaptureThread, FrameBuffer};
pub use pixel::{detect_pixel, PixelTarget};
pub use template::{
    detect_template, match_gray, match_template, rgb_to_gray, validate_template_name, GrayImage,
    MatchBox, Template, TemplateError, TemplateLibrary,
};
pub use types::{now_unix_ms, DetectionProvider, DetectionResult, StrategyKind};
