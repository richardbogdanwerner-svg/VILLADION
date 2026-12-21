//! Screen frames and the capture source abstraction.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crate::errors::{CoreError, Result};

/// Monotonic frame identifier.
pub type FrameId = u64;

/// One RGB screenshot. Pixels are stored row-major, 3 bytes per pixel.
#[derive(Debug, Clone)]
pub struct Frame {
    pub id: FrameId,
    /// Monotonic capture time. Used for freshness and age checks only.
    pub captured_at: Instant,
    pub width: u32,
    pub height: u32,
    pub rgb: Vec<u8>,
}

impl Frame {
    /// Build a frame from raw RGB bytes. Rejects wrong-sized buffers.
    pub fn new(
        id: FrameId,
        captured_at: Instant,
        width: u32,
        height: u32,
        rgb: Vec<u8>,
    ) -> Result<Self> {
        let expected = width as usize * height as usize * 3;
        if width == 0 || height == 0 {
            return Err(CoreError::Invalid("frame has a zero dimension".into()));
        }
        if rgb.len() != expected {
            return Err(CoreError::Invalid(format!(
                "frame buffer has {} bytes, expected {expected}",
                rgb.len()
            )));
        }
        Ok(Self {
            id,
            captured_at,
            width,
            height,
            rgb,
        })
    }

    /// Create an all-black frame with a fresh id.
    pub fn black(width: u32, height: u32, next_id: &AtomicU64) -> Self {
        let id = next_id.fetch_add(1, Ordering::Relaxed);
        Self {
            id,
            captured_at: Instant::now(),
            width,
            height,
            rgb: vec![0; width as usize * height as usize * 3],
        }
    }

    pub fn pixel(&self, x: u32, y: u32) -> [u8; 3] {
        let index = ((y * self.width + x) * 3) as usize;
        [self.rgb[index], self.rgb[index + 1], self.rgb[index + 2]]
    }

    pub fn set_pixel(&mut self, x: u32, y: u32, rgb: [u8; 3]) {
        let index = ((y * self.width + x) * 3) as usize;
        self.rgb[index..index + 3].copy_from_slice(&rgb);
    }

    pub fn fill_rect(&mut self, x: u32, y: u32, w: u32, h: u32, rgb: [u8; 3]) {
        for py in y..(y + h).min(self.height) {
            for px in x..(x + w).min(self.width) {
                self.set_pixel(px, py, rgb);
            }
        }
    }

    pub fn age(&self) -> Duration {
        self.captured_at.elapsed()
    }

    /// True when the frame is older than ``max_age``.
    pub fn is_stale(&self, max_age: Duration) -> bool {
        self.age() > max_age
    }
}

/// A frame producer. Implementations are responsible for thread safety.
pub trait FrameSource: Send + Sync {
    /// Capture one frame.
    fn capture(&self) -> Result<Frame>;
    /// Human-readable source name for diagnostics.
    fn name(&self) -> &str;
    /// Resolution of the source, when known.
    fn resolution(&self) -> Option<(u32, u32)>;
}

/// Deterministic frame source for tests and the offline simulator.
pub struct SyntheticSource {
    width: u32,
    height: u32,
    next_id: AtomicU64,
    rgb: Vec<u8>,
}

impl SyntheticSource {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            next_id: AtomicU64::new(1),
            rgb: vec![0; width as usize * height as usize * 3],
        }
    }

    pub fn with_image(width: u32, height: u32, rgb: Vec<u8>) -> Self {
        Self {
            width,
            height,
            next_id: AtomicU64::new(1),
            rgb,
        }
    }
}

impl FrameSource for SyntheticSource {
    fn capture(&self) -> Result<Frame> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        Frame::new(
            id,
            Instant::now(),
            self.width,
            self.height,
            self.rgb.clone(),
        )
    }

    fn name(&self) -> &str {
        "synthetic"
    }

    fn resolution(&self) -> Option<(u32, u32)> {
        Some((self.width, self.height))
    }
}

/// A source that always fails. Used to test capture error handling.
pub struct FailingSource;

impl FrameSource for FailingSource {
    fn capture(&self) -> Result<Frame> {
        Err(CoreError::FrameSource("simulated capture failure".into()))
    }

    fn name(&self) -> &str {
        "failing"
    }

    fn resolution(&self) -> Option<(u32, u32)> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_validation() {
        let ok = Frame::new(1, Instant::now(), 4, 4, vec![0; 48]);
        assert!(ok.is_ok());
        assert!(Frame::new(2, Instant::now(), 4, 4, vec![0; 3]).is_err());
        assert!(Frame::new(3, Instant::now(), 0, 4, vec![]).is_err());
    }

    #[test]
    fn synthetic_source_is_deterministic() {
        let source = SyntheticSource::new(8, 8);
        let a = source.capture().unwrap();
        let b = source.capture().unwrap();
        assert_eq!(a.id + 1, b.id);
        assert!(a.rgb.iter().all(|&v| v == 0));
        assert_eq!(source.resolution(), Some((8, 8)));
    }
}
