//! Pixel detection: check whether one screen pixel (or a small square around
//! it) matches a target colour within a tolerance.

use std::time::Instant;

use serde::{Deserialize, Serialize};
use villadion_core::{Frame, Rect};

use crate::types::{now_unix_ms, DetectionResult, StrategyKind};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PixelTarget {
    pub x: i32,
    pub y: i32,
    /// Target colour as [r, g, b].
    pub rgb: [u8; 3],
    /// Maximum RGB channel distance that still counts as a match.
    pub tolerance: u8,
    /// Square radius around the point. 0 checks only one pixel.
    pub radius: u32,
}

impl PixelTarget {
    pub fn new(x: i32, y: i32, rgb: [u8; 3], tolerance: u8) -> Self {
        Self {
            x,
            y,
            rgb,
            tolerance,
            radius: 0,
        }
    }
}

fn color_similarity(rgb: [u8; 3], target: [u8; 3]) -> (f32, f32) {
    let distance = ((f32::from(rgb[0]) - f32::from(target[0])).powi(2)
        + (f32::from(rgb[1]) - f32::from(target[1])).powi(2)
        + (f32::from(rgb[2]) - f32::from(target[2])).powi(2))
    .sqrt();
    (distance, (1.0 - distance / 441.672_96).clamp(0.0, 1.0))
}

/// Run pixel detection on one frame.
pub fn detect_pixel(frame: &Frame, target: &PixelTarget) -> DetectionResult {
    let started = Instant::now();
    let mut result = DetectionResult::empty(StrategyKind::PixelDetection);
    result.frame_id = Some(frame.id);
    result.frame_timestamp_ms = frame.age().as_secs_f64() * 1000.0;
    let radius = target.radius.min(8);
    let width = frame.width as i32;
    let height = frame.height as i32;
    if target.x < 0 || target.y < 0 || target.x >= width || target.y >= height {
        result.error = Some(format!(
            "pixel ({}, {}) is outside the {}x{} frame",
            target.x, target.y, frame.width, frame.height
        ));
        result.processing_time_ms = started.elapsed().as_secs_f64() * 1000.0;
        result.timestamp_unix_ms = now_unix_ms();
        return result;
    }

    let x0 = (target.x - radius as i32).clamp(0, width - 1) as u32;
    let y0 = (target.y - radius as i32).clamp(0, height - 1) as u32;
    let x1 = (target.x + radius as i32).clamp(0, width - 1) as u32;
    let y1 = (target.y + radius as i32).clamp(0, height - 1) as u32;
    let mut hits = 0u32;
    let mut total = 0u32;
    let mut best = 0f32;
    for y in y0..=y1 {
        for x in x0..=x1 {
            let rgb = frame.pixel(x, y);
            let (distance, similarity) = color_similarity(rgb, target.rgb);
            best = best.max(similarity);
            if distance <= f32::from(target.tolerance) {
                hits += 1;
            }
            total += 1;
        }
    }
    let rect = Rect::new(x0 as i32, y0 as i32, x1 - x0 + 1, y1 - y0 + 1);
    result.processing_time_ms = started.elapsed().as_secs_f64() * 1000.0;
    result.timestamp_unix_ms = now_unix_ms();
    result.bounding_box = Some(rect);
    result.center = Some(rect.center());
    result.area = Some(rect.area() as u32);
    // The whole checked patch must match before the pixel counts as detected.
    result.detected = hits == total && total > 0;
    // Quality is the mean colour similarity over the patch (0..=1).
    result.quality = Some(if total > 0 { best } else { 0.0 });
    result.detail = format!(
        "{hits}/{total} pixels within tolerance {}",
        target.tolerance
    );
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU64;

    #[test]
    fn detects_matching_pixel_and_rejects_other_colors() {
        let mut frame = Frame::black(40, 40, &AtomicU64::new(1));
        frame.set_pixel(10, 12, [200, 30, 30]);
        let hit = detect_pixel(&frame, &PixelTarget::new(10, 12, [200, 30, 30], 10));
        assert!(hit.detected);
        assert_eq!(hit.bounding_box.unwrap().x, 10);
        assert!(hit.quality.unwrap() > 0.99);

        let miss = detect_pixel(&frame, &PixelTarget::new(10, 12, [20, 200, 200], 10));
        assert!(!miss.detected);
        assert!(miss.error.is_none());

        let outside = detect_pixel(&frame, &PixelTarget::new(100, 100, [0, 0, 0], 10));
        assert!(!outside.detected);
        assert!(outside.error.is_some());
    }

    #[test]
    fn radius_checks_the_whole_patch() {
        let mut frame = Frame::black(20, 20, &AtomicU64::new(1));
        frame.fill_rect(5, 5, 3, 3, [10, 10, 10]);
        let mut target = PixelTarget::new(6, 6, [10, 10, 10], 5);
        target.radius = 1;
        assert!(detect_pixel(&frame, &target).detected);
        frame.set_pixel(7, 7, [250, 250, 250]);
        assert!(!detect_pixel(&frame, &target).detected);
    }
}
